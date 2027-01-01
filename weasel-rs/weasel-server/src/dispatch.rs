//! Translate the wire header once, and own the reply/serialization policy.
//! Windows-specific rendering and native calls are effects, not wire logic.

use std::io;
mod gate;
use gate::{Access, Gate};

use weasel_ipc::{Command, RequestHeader};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    FindSession,
    StartSession,
    EndSession,
    ProcessKey,
    FocusIn,
    FocusOut,
    InputPosition,
    StartMaintenance,
    EndMaintenance,
    CommitComposition,
    ClearComposition,
    SelectCandidate,
    HighlightCandidate,
    ChangePage,
    TrayCommand,
    ReloadRenderPreferences,
    ReloadFrontendConfig,
}

/// Legacy packed position before the native per-monitor DPI conversion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct InputPosition {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl InputPosition {
    pub fn decode(raw: u32) -> Self {
        let scale = if raw >> 31 != 0 { 2 } else { 1 };
        let signed_12 = |bits: u32| {
            (i32::from((bits & 0x7ff) as u16) - i32::from((bits & 0x800) as u16)) * scale
        };
        let left = signed_12(raw);
        let top = signed_12(raw >> 12);
        let height = ((raw >> 24) & 0x7f) as i32 * scale;
        Self {
            left,
            top,
            right: left + 6,
            bottom: top + height,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Invocation {
    pub operation: Operation,
    pub command_id: u32,
    pub parameter: u32,
    pub session_id: u32,
    pub keycode: u16,
    pub modifiers: u16,
    pub position: InputPosition,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Acknowledge {
    Zero,
    Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Plan {
    invocation: Option<Invocation>,
    acknowledge: Acknowledge,
    shutdown: bool,
}

fn plan(header: RequestHeader) -> Plan {
    use Acknowledge::{Value, Zero};
    use Operation as Op;
    let (operation, acknowledge) = match header.command() {
        Some(Command::Echo) => (Op::FindSession, Value),
        Some(Command::StartSession) => (Op::StartSession, Value),
        Some(Command::EndSession) => (Op::EndSession, Value),
        Some(Command::ProcessKeyEvent) => (Op::ProcessKey, Value),
        Some(Command::FocusIn) => (Op::FocusIn, Zero),
        Some(Command::FocusOut) => (Op::FocusOut, Zero),
        Some(Command::UpdateInputPosition) => (Op::InputPosition, Zero),
        Some(Command::StartMaintenance) => (Op::StartMaintenance, Zero),
        Some(Command::EndMaintenance) => (Op::EndMaintenance, Zero),
        Some(Command::CommitComposition) => (Op::CommitComposition, Zero),
        Some(Command::ClearComposition) => (Op::ClearComposition, Zero),
        Some(Command::SelectCandidate) => (Op::SelectCandidate, Zero),
        Some(Command::HighlightCandidate) => (Op::HighlightCandidate, Zero),
        Some(Command::ChangePage) => (Op::ChangePage, Zero),
        Some(Command::TrayCommand) => (Op::TrayCommand, Value),
        Some(Command::ReloadRenderPreferences) => (Op::ReloadRenderPreferences, Value),
        Some(Command::ReloadFrontendConfig) => (Op::ReloadFrontendConfig, Value),
        command => {
            return Plan {
                invocation: None,
                acknowledge: Zero,
                shutdown: command == Some(Command::ShutdownServer),
            };
        }
    };
    let invocation = Invocation {
        operation,
        command_id: header.command_id,
        parameter: if operation == Op::ChangePage {
            u32::from(header.parameter != 0)
        } else {
            header.parameter
        },
        session_id: header.session_id,
        keycode: if operation == Op::ProcessKey {
            header.parameter as u16
        } else {
            0
        },
        modifiers: if operation == Op::ProcessKey {
            (header.parameter >> 16) as u16
        } else {
            0
        },
        position: if operation == Op::InputPosition {
            InputPosition::decode(header.parameter)
        } else {
            InputPosition::default()
        },
    };
    Plan {
        invocation: Some(invocation),
        acknowledge,
        shutdown: false,
    }
}

/// A completed invocation may carry an unacknowledged resource. The transport
/// owner receives it outside the dispatch gate and must commit or roll it back
/// according to whether the reply is sent.
pub struct Outcome<T = ()> {
    value: u32,
    rollback: Option<T>,
}

impl<T> Outcome<T> {
    pub fn value(value: u32) -> Self {
        Self {
            value,
            rollback: None,
        }
    }

    pub fn with_rollback(value: u32, rollback: T) -> Self {
        Self {
            value,
            rollback: Some(rollback),
        }
    }
}

/// The engine and its presentation state are shared by all pipe workers.
/// It must never be held while waiting for a peer to read the response.
#[derive(Default)]
pub struct Dispatcher {
    gate: Gate,
}

impl Dispatcher {
    /// Fast identity probe. Do not call the engine or wait behind an input
    /// request. A pending maintenance transition still invalidates the probe.
    pub fn probe_session(&self, id: u32, present: bool) -> u32 {
        if present && self.gate.sessions_available() {
            id
        } else {
            0
        }
    }

    /// Apply a native window effect only when no worker is inside the
    /// engine. The message thread must not block while a worker may be
    /// waiting for a synchronous sent window message.
    pub fn try_run<T>(&self, effect: impl FnOnce() -> T) -> Option<T> {
        let _guard = self.gate.try_acquire()?;
        Some(effect())
    }

    /// Worker-only blocking coordination for post-transport cleanup.
    /// Unlike the native window thread, workers may wait for the gate.
    #[cfg(all(windows, any(feature = "native-engine", feature = "desktop-host")))]
    pub(crate) fn run_locked(&self, effect: impl FnOnce()) {
        let _guard = self.gate.acquire(Access::Control).expect("control access");
        effect();
    }

    #[cfg(all(windows, any(feature = "native-engine", feature = "desktop-host")))]
    pub(crate) fn maintenance(&self) -> impl Drop + '_ {
        self.gate.maintenance()
    }

    #[cfg(all(windows, any(feature = "native-engine", feature = "desktop-host")))]
    pub(crate) fn set_suspended(&self, suspended: bool) {
        self.gate.set_suspended(suspended);
    }
    /// Run a single protocol request, preserving the old acknowledgement
    /// and shutdown order. Native callbacks may append output under the
    /// lock, but the actual transport write happens after releasing it.
    pub fn handle<W, T>(
        &self,
        header: RequestHeader,
        reply: &mut W,
        stopped: impl FnOnce() -> bool,
        invoke: impl FnOnce(Invocation, &mut W) -> io::Result<Outcome<T>>,
        send: impl FnOnce(u32, Option<T>, &mut W) -> io::Result<()>,
        shutdown: impl FnOnce(),
    ) -> io::Result<()> {
        let plan = plan(header);
        let outcome = {
            let operation = plan.invocation.map(|request| request.operation);
            let transition = matches!(
                operation,
                Some(Operation::StartMaintenance | Operation::EndMaintenance)
            );
            // Declare pending maintenance before waiting for the current request:
            // queued input must wake rather than wait behind a long native call.
            let _maintenance = transition.then(|| self.gate.maintenance());
            let access = if transition || plan.invocation.is_none() {
                Access::Control
            } else if matches!(
                operation,
                Some(
                    Operation::StartSession
                        | Operation::HighlightCandidate
                        | Operation::ChangePage
                        | Operation::TrayCommand
                        | Operation::FocusOut
                        | Operation::EndSession
                        | Operation::InputPosition
                )
            ) {
                // When the deployer owns the database, the engine is already
                // stopped. Preserve legacy harmless UI/status operations and
                // allow StartSession to recover after a crashed deployer.
                // During a live transition all of them still bypass the gate.
                Access::WhileSuspended
            } else {
                Access::Input
            };
            // A cold session can legitimately be expensive once admitted,
            // but don't enqueue another cold load behind a stalled engine.
            let guard = if operation == Some(Operation::StartSession) {
                self.gate
                    .acquire_for(access, std::time::Duration::from_millis(100))
            } else {
                self.gate.acquire(access)
            };
            if stopped() {
                return Ok(());
            }
            match (guard, plan.invocation) {
                (Some(_guard), Some(invocation)) => invoke(invocation, reply)?,
                _ => Outcome::value(0),
            }
        };
        let ack = match plan.acknowledge {
            Acknowledge::Zero => 0,
            Acknowledge::Value => outcome.value,
        };
        let sent = send(ack, outcome.rollback, reply);
        if plan.shutdown {
            // Even a disconnected peer must not prevent a shutdown request
            // that already reached the dispatch gate from stopping the host.
            shutdown();
        }
        sent
    }
}

#[cfg(test)]
mod tests;
