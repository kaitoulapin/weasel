//! Renderer-window client reuses the authenticated pipe and DLL-pinned callback.
use super::*;
use crate::graphics::bridge::{ExternalAction, ExternalDrawRequest};
use std::collections::VecDeque;
use tokio::io::AsyncRead;
use weasel_core::{
    Style,
    candidate::frame::{CandidateAction, FrameContent, FrameStatus},
};
use weasel_ipc::render::wire::{RendererKind, WindowAction, WindowState};

/// A highlight-only acknowledgement advances the frame revision, but not
/// the input revision. Compare every other snapshot field, including caret,
/// foreground identity, style, page and exact candidate data.
fn retain_input_revision(
    next: &mut RenderSnapshot,
    previous: &RenderSnapshot,
    pending_highlight: Option<(FrameId, u32)>,
) {
    let (Some(previous_id), Some(mut next_id)) = (previous.id, next.id) else {
        return;
    };
    if previous_id.stream != next_id.stream {
        return;
    }
    let (Some(previous_content), Some(next_content)) = (&previous.content, &mut next.content)
    else {
        return;
    };
    let highlight = std::mem::replace(&mut next_content.highlighted, previous_content.highlighted);
    // Only a dispatched highlight for this exact prior frame can explain a
    // new candidate-dependent preedit. A keyboard edit or unrelated update
    // must still invalidate older actions.
    let ack = pending_highlight.is_some_and(|(id, index)| {
        id == previous_id
            && u32::try_from(highlight).ok() == Some(index)
            && highlight != previous_content.highlighted
    });
    let preedit =
        ack.then(|| std::mem::replace(&mut next_content.preedit, previous_content.preedit.clone()));
    next.id = previous.id;
    let same = next == previous;
    if let Some(content) = next.content.as_mut() {
        content.highlighted = highlight;
        if let Some(preedit) = preedit {
            content.preedit = preedit;
        }
    }
    if same {
        next_id.input_revision = previous_id.input_revision;
    }
    next.id = Some(next_id);
}

/// Only a selection may cross a highlight-only frame acknowledgement. All
/// other actions require the exact latest frame; old input/connection
/// generations or unknown future revisions never authorize a selection.
fn accepts_action(latest: &RenderSnapshot, action: &WindowAction) -> bool {
    let (Some(now), Some(id)) = (latest.id, action.id) else {
        return false;
    };
    let same_generation = id.stream == now.stream && id.input_revision == now.input_revision;
    let valid_revision =
        id == now || (action.action == 1 && same_generation && id.revision < now.revision);
    valid_revision
        && match action.action {
            1 | 2 => {
                (action.index as usize) < latest.content.as_ref().map_or(0, |c| c.candidates.len())
            }
            3..=6 => true,
            _ => false,
        }
}

#[derive(Default)]
pub(super) struct Mailbox {
    state: Option<WindowState>,
    actions: VecDeque<WindowAction>,
}

#[derive(Default)]
pub(in crate::graphics) struct Presenter {
    connection: Option<Connection>,
    latest: Option<RenderSnapshot>,
    next_revision: u64,
    mode: u8,
    last_retry: Option<Instant>,
    pending_highlight: Option<(FrameId, u32)>,
    #[cfg(test)]
    pub(in crate::graphics) expected: Option<std::path::PathBuf>,
    #[cfg(test)]
    pub(in crate::graphics) endpoint: Option<String>,
    #[cfg(test)]
    fixture_foreground: u64,
}

impl Presenter {
    fn foreground_window(&self) -> u64 {
        #[cfg(test)]
        if self.fixture_foreground != 0 {
            return self.fixture_foreground;
        }
        #[cfg(test)]
        if let Some(value) = crate::graphics::remote::model::fixture_foreground_file() {
            return value;
        }
        // SAFETY: querying the current foreground HWND returns a borrowed numeric identity.
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() as usize as u64
        }
    }
    pub fn hide(&mut self) {
        self.connection = None;
        self.latest = None;
        self.last_retry = None;
        self.pending_highlight = None;
    }
    pub fn submit(
        &mut self,
        content: &FrameContent,
        status: &FrameStatus,
        style: &Style,
        r: ExternalDrawRequest,
    ) -> bool {
        let Some((mode, _)) = weasel_core::render_backend::decode_independent_mode(r.mode) else {
            self.hide();
            return false;
        };
        if self.mode != mode {
            self.hide();
            self.mode = mode;
        }
        if let Some(connection) = &self.connection
            && connection.failed.load(Ordering::Acquire)
        {
            if connection.renderer_exited.load(Ordering::Acquire) {
                self.last_retry = None;
            }
            self.connection = None;
            self.latest = None;
            self.pending_highlight = None;
        }
        if self.connection.is_none() {
            if self
                .last_retry
                .is_some_and(|at| at.elapsed() < Duration::from_millis(250))
            {
                return false;
            }
            self.last_retry = Some(Instant::now());
            self.connection = Connection::start(
                r.hwnd,
                mode,
                0,
                None,
                #[cfg(test)]
                self.expected.clone(),
                #[cfg(test)]
                self.endpoint.clone(),
            );
        }
        let Some(connection) = self.connection.as_ref() else {
            return false;
        };
        self.next_revision = self.next_revision.wrapping_add(1).max(1);
        let id = FrameId {
            stream: Some(connection.stream),
            revision: self.next_revision,
            input_revision: self.next_revision,
        };
        let Ok(mut snapshot) = encode_snapshot(SnapshotInput {
            id,
            content,
            status,
            style,
            anchor: r.anchor,
            work_area: r.work,
            dpi: r.dpi,
            pointer: None,
            reversed: false,
        }) else {
            self.hide();
            return false;
        };
        snapshot.foreground_window = self.foreground_window();
        if snapshot.foreground_window == 0 {
            self.hide();
            return false;
        }
        if let Some(previous) = &self.latest {
            let current = snapshot.id;
            snapshot.id = previous.id;
            if &snapshot == previous && self.shown().is_none_or(|s| s.visible) {
                return true;
            }
            snapshot.id = current;
            retain_input_revision(&mut snapshot, previous, self.pending_highlight.take());
        }
        connection.requests.send_replace(Some(snapshot.clone()));
        self.latest = Some(snapshot);
        true
    }
    #[cfg(all(test, feature = "independent-renderer"))]
    pub(in crate::graphics) fn fixture(
        expected: std::path::PathBuf,
        endpoint: String,
        foreground: u64,
    ) -> Self {
        Self {
            expected: Some(expected),
            endpoint: Some(endpoint),
            fixture_foreground: foreground,
            ..Default::default()
        }
    }
    #[cfg(all(test, feature = "independent-renderer"))]
    pub(in crate::graphics) fn latest_id(&self) -> Option<FrameId> {
        self.latest.as_ref()?.id
    }
    pub fn shown(&self) -> Option<WindowState> {
        let c = self.connection.as_ref()?;
        if c.failed.load(Ordering::Acquire) {
            return None;
        }
        c.external_mailbox.try_lock().ok()?.state
    }
    pub fn take_action(&mut self) -> ExternalAction {
        let empty = ExternalAction {
            action: CandidateAction::None,
            index: 0,
        };
        let Some(connection) = self.connection.as_ref() else {
            return empty;
        };
        let Some(latest) = self.latest.as_ref() else {
            return empty;
        };
        if latest.foreground_window != self.foreground_window() {
            return empty;
        }
        // The IPC worker releases this short value-only lock before notifying us.
        let Ok(mut mailbox) = connection.external_mailbox.lock() else {
            return empty;
        };
        while let Some(event) = mailbox.actions.pop_front() {
            if accepts_action(latest, &event) {
                if event.action == 2 {
                    self.pending_highlight = event.id.map(|id| (id, event.index));
                } else {
                    self.pending_highlight = None;
                }
                return ExternalAction {
                    action: match event.action {
                        1 => CandidateAction::Select,
                        2 => CandidateAction::Highlight,
                        3 => CandidateAction::PreviousPage,
                        4 => CandidateAction::NextPage,
                        5 => CandidateAction::ScrollUp,
                        6 => CandidateAction::ScrollDown,
                        _ => CandidateAction::None,
                    },
                    index: event.index as usize,
                };
            }
        }
        empty
    }
}
pub(super) async fn run<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    context: Context,
    mut reader: Reader<R>,
    mut writer: Writer<W>,
    gpu: GpuApi,
) -> Result<(), String> {
    let connect = Connect {
        stream: Some(context.stream),
        transport: TransportKind::RendererWindow as i32,
        gpu: gpu as i32,
        byte_capacity: 0,
        renderer: if matches!(context.mode, 1 | 9) {
            RendererKind::Direct2d
        } else {
            RendererKind::Vello
        } as i32,
        d2d_cpu_first: context.mode == 9,
        extent: None,
        allow_pull_handles: false,
    };
    writer
        .send(&Envelope::new(Payload::Connect(connect)), CONNECT_TIMEOUT)
        .await
        .map_err(|e| format!("{e:?}"))?;
    match reader
        .receive(CONNECT_TIMEOUT)
        .await
        .map_err(|e| format!("{e:?}"))?
        .payload
    {
        Some(Payload::WindowReady(stream)) if stream == context.stream => {}
        _ => return Err("invalid renderer-window handshake".into()),
    }
    let mut rx = context.rx.clone();
    let stream = context.stream;
    let latest = context.rx.clone();
    // Read and write loops own distinct halves. No partial frame is cancelled except on terminal shutdown.
    let send = async {
        loop {
            if rx.has_changed().is_err() {
                return Ok(());
            }
            let snapshot = rx.borrow_and_update().clone();
            if let Some(snapshot) = snapshot {
                writer
                    .send(
                        &Envelope::new(Payload::Snapshot(Box::new(snapshot))),
                        CONNECT_TIMEOUT,
                    )
                    .await
                    .map_err(|e| format!("{e:?}"))?;
            }
            if rx.changed().await.is_err() {
                return Ok(());
            }
        }
    };
    let receive = async {
        loop {
            let payload = reader
                .receive(Duration::from_secs(300))
                .await
                .map_err(|e| format!("{e:?}"))?
                .payload;
            let mut box_ = context
                .external_mailbox
                .lock()
                .map_err(|_| "window mailbox poisoned")?;
            match payload {
                Some(Payload::WindowState(state))
                    if state.id.and_then(|i| i.stream) == Some(stream) =>
                {
                    box_.state = Some(state);
                }
                Some(Payload::WindowAction(action))
                    if latest
                        .borrow()
                        .as_ref()
                        .is_some_and(|snapshot| accepts_action(snapshot, &action)) =>
                {
                    if box_.actions.len() >= 32 {
                        return Err("renderer action queue overflow".into());
                    }
                    box_.actions.push_back(action);
                }
                Some(Payload::WindowAction(_)) => continue,
                _ => return Err("invalid renderer-window message".into()),
            }
            drop(box_);
            // SAFETY: a value-only notification; the owning TIP thread checks its live connection.
            unsafe {
                PostMessageW(context.hwnd as *mut _, WM_APP + 2, 0, 0);
            }
        }
    };
    tokio::select! { result=send => result, result=receive => result }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn snapshot(revision: u64) -> RenderSnapshot {
        RenderSnapshot {
            id: Some(FrameId {
                stream: Some(StreamId {
                    session: 1,
                    connection_epoch: 1,
                    context_generation: 1,
                    window_generation: 1,
                    surface_generation: 1,
                }),
                revision,
                input_revision: revision,
            }),
            foreground_window: 100,
            content: Some(weasel_ipc::render::wire::Content {
                candidates: vec![Default::default(), Default::default()],
                ..Default::default()
            }),
            ..Default::default()
        }
    }
    #[test]
    fn delayed_selection_survives_only_highlight_acknowledgement() {
        let old = snapshot(7);
        let mut updated = snapshot(8);
        updated.content.as_mut().unwrap().highlighted = 1;
        retain_input_revision(&mut updated, &old, None);
        let select = WindowAction {
            id: old.id,
            action: 1,
            index: 1,
        };
        assert_eq!(updated.id.unwrap().input_revision, 7);
        assert!(accepts_action(&updated, &select));
        assert!(!accepts_action(
            &updated,
            &WindowAction {
                action: 2,
                ..select
            }
        ));
        assert!(!accepts_action(
            &updated,
            &WindowAction { index: 2, ..select }
        ));
        for change in [0, 1, 2, 3, 4, 5] {
            let mut next = updated.clone();
            next.id = snapshot(9).id;
            match change {
                0 => next.content.as_mut().unwrap().current_page += 1,
                1 => next.content.as_mut().unwrap().candidates[0].units = vec![65, 0],
                2 => next.foreground_window += 1,
                3 => next.dpi += 1,
                4 => {
                    next.anchor = Some(weasel_ipc::render::wire::Rect {
                        left: 1,
                        ..Default::default()
                    })
                }
                _ => {
                    next.id
                        .as_mut()
                        .unwrap()
                        .stream
                        .as_mut()
                        .unwrap()
                        .connection_epoch += 1
                }
            }
            retain_input_revision(&mut next, &updated, None);
            assert_eq!(next.id.unwrap().input_revision, 9);
            assert!(!accepts_action(&next, &select));
        }
        let mut preedit_ack = snapshot(10);
        preedit_ack.content.as_mut().unwrap().highlighted = 1;
        preedit_ack.content.as_mut().unwrap().preedit = Some(weasel_ipc::render::wire::Text {
            units: vec![65, 0],
            attributes: vec![],
        });
        let mut unsolicited = preedit_ack.clone();
        retain_input_revision(&mut unsolicited, &old, None);
        assert!(!accepts_action(&unsolicited, &select));
        retain_input_revision(&mut preedit_ack, &old, Some((old.id.unwrap(), 1)));
        assert!(accepts_action(&preedit_ack, &select));
        let future = WindowAction {
            id: Some(FrameId {
                revision: 100,
                ..updated.id.unwrap()
            }),
            ..select
        };
        assert!(!accepts_action(&updated, &future));
    }
}
