//! Native requests translated into engine operations and ordered UI effects.
//! The window adapter performs rendering and executes the final activation
//! only after sending any IPC response and updating the window.
use std::ffi::CStr;
use std::ops::Range;

use crate::SessionEngine;
use crate::key::KeyEvent;
use crate::registry::{IpcId, SessionRegistry};
use crate::service::ServiceState;

bitflags::bitflags! {
    /// Only effects sent to the C++ renderer. Rust activation is not a native bit.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NativeEffects: u32 {
        const RESPOND = 1;
        const REFRESH = 2;
        const ERASE_STYLE = 8;
        const RELOAD_STYLE = 16;
    }
}

pub enum Command<'a> {
    Find,
    Remove,
    Key(KeyEvent),
    Commit,
    Clear,
    Select(usize),
    Highlight(usize),
    Page(rime_api::PageDirection),
    FocusIn,
    FocusOut,
    Position,
    SetOption(&'a CStr, bool),
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Plan {
    pub(crate) target: IpcId,
    effects: NativeEffects,
    activate_after_effects: bool,
    pub(crate) handled: bool,
}

impl Plan {
    pub fn target(&self) -> u32 {
        self.target
    }

    pub fn handled(&self) -> bool {
        self.handled
    }

    /// Native presentation effects, without the Rust-owned activation step.
    pub fn native_effects(&self) -> NativeEffects {
        self.effects
    }

    /// Activation must follow the response and native UI refresh, not precede
    /// them. This takes a fresh, exclusive borrow after those effects complete.
    pub fn finish_activation(&self, registry: &mut SessionRegistry) {
        if self.activate_after_effects {
            registry.set_active(self.target);
        }
    }
}

pub fn dispatch(
    engine: &SessionEngine,
    registry: &mut SessionRegistry,
    id: IpcId,
    command: Command<'_>,
) -> Plan {
    let ready = engine.service_state == ServiceState::Ready;
    let mut plan = Plan {
        target: id,
        ..Plan::default()
    };
    // Preserve the legacy exceptions: highlight/page/option and focus-out
    // still perform their normal UI effects during maintenance.
    if !ready
        && !matches!(
            command,
            Command::Highlight(_) | Command::Page(_) | Command::SetOption(_, _) | Command::FocusOut
        )
    {
        return plan;
    }
    match command {
        Command::Find => {
            let session = registry.lookup(id);
            plan.handled = session != 0 && engine.find(session);
        }
        Command::Remove => {
            registry.remove(engine, id);
            plan.effects = NativeEffects::ERASE_STYLE;
        }
        Command::Key(key) => {
            let schema_changed = engine.sync_global_schema(registry.lookup(id));
            plan.handled = engine.process_key(registry.lookup(id), key);
            plan.effects = NativeEffects::RESPOND | NativeEffects::REFRESH;
            if schema_changed {
                plan.effects |= NativeEffects::RELOAD_STYLE;
            }
            plan.activate_after_effects = true;
        }
        Command::Commit => {
            engine.commit(registry.lookup(id));
            plan.effects = NativeEffects::REFRESH;
            plan.activate_after_effects = true;
        }
        Command::Clear => {
            engine.clear(registry.lookup(id));
            plan.effects = NativeEffects::REFRESH;
            plan.activate_after_effects = true;
        }
        Command::Select(index) => {
            engine.select(registry.lookup(id), index);
        }
        Command::Highlight(index) => {
            plan.handled = engine.highlight(registry.lookup(id), index);
            plan.effects = NativeEffects::RESPOND | NativeEffects::REFRESH;
        }
        Command::Page(direction) => {
            plan.handled = engine.change_page(registry.lookup(id), direction);
            plan.effects = NativeEffects::RESPOND | NativeEffects::REFRESH;
        }
        Command::FocusIn => {
            let schema_changed = engine.sync_global_schema(registry.lookup(id));
            plan.effects = NativeEffects::REFRESH;
            if schema_changed {
                plan.effects |= NativeEffects::RELOAD_STYLE;
            }
            plan.activate_after_effects = true;
        }
        Command::FocusOut => {
            registry.set_active(0);
            if ready {
                engine.cleanup_stale_sessions();
                registry.prune_untracked(engine);
            }
        }
        Command::Position => {
            if registry.active() != id {
                let schema_changed = engine.sync_global_schema(registry.lookup(id));
                plan.effects = NativeEffects::REFRESH;
                if schema_changed {
                    plan.effects |= NativeEffects::RELOAD_STYLE;
                }
                plan.activate_after_effects = true;
            }
        }
        Command::SetOption(name, value) => {
            registry.set_option(engine, id, name, value);
            plan.target = if id == 0 { registry.active() } else { id };
            plan.effects = NativeEffects::REFRESH;
        }
    }
    plan
}

/// Last complete client_app line before the protocol terminator. The old
/// wispanstream ignored a final line without a newline and did not strip CR
/// or embedded NULs; preserve that behavior. Windows case conversion remains
/// in the native text adapter rather than changing its Unicode semantics.
pub fn client_app(input: &[u16]) -> Option<Range<usize>> {
    const PREFIX: &[u8] = b"session.client_app=";
    let mut offset = 0;
    let mut result = None;
    for line in input.split_inclusive(|unit| *unit == 10) {
        let Some(content) = line.strip_suffix(&[10]) else {
            break;
        };
        if content == [46] {
            break;
        }
        if content.get(..PREFIX.len()).is_some_and(|head| {
            head.iter()
                .zip(PREFIX)
                .all(|(&unit, &byte)| unit == u16::from(byte))
        }) {
            result = Some(offset + PREFIX.len()..offset + content.len());
        }
        offset += line.len();
    }
    result
}

pub(crate) fn tray_delayed(engine: &SessionEngine, session: rime_api::SessionId) -> bool {
    let mut app = [0u8; 256];
    let found = engine.runtime().is_some_and(|runtime| {
        runtime
            .property_into(session, c"client_app", &mut app[..255])
            .unwrap_or(false)
    });
    !found || CStr::from_bytes_until_nul(&app).is_ok_and(|value| value == c"explorer.exe")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn client_parser_preserves_legacy_line_boundaries() {
        for (request, expected) in [
            ("session.client_app=ONE.EXE\n.\n", Some("ONE.EXE")),
            (
                "session.client_app=ONE\nsession.client_app=TWO\n.\nsession.client_app=THREE\n",
                Some("TWO"),
            ),
            (
                "session.client_app=ONE\nsession.client_app=TWO",
                Some("ONE"),
            ),
            ("session.client_app=ONE", None),
            ("session.client_app=\n.\n", Some("")),
            ("SESSION.CLIENT_APP=x\n", None),
            ("session.client_app=x\r\n", Some("x\r")),
            ("session.client_app=\0rest\n", Some("\0rest")),
        ] {
            let wide: Vec<_> = request.encode_utf16().collect();
            assert_eq!(
                client_app(&wide).map(|range| String::from_utf16_lossy(&wide[range])),
                expected.map(str::to_owned)
            );
        }
    }
}
