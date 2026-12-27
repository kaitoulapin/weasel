//! Safe native boundary for the optional renderer-owned HWND path.
use super::bridge::{ExternalAction, ExternalDrawRequest};
use weasel_core::{
    Style,
    candidate::frame::{FrameContent, FrameStatus},
};

pub struct ExternalPresenter {
    #[cfg(feature = "independent-presenter")]
    inner: super::remote::client::external::Presenter,
}

pub fn new_external_presenter() -> Box<ExternalPresenter> {
    Box::new(ExternalPresenter {
        #[cfg(feature = "independent-presenter")]
        inner: Default::default(),
    })
}

pub fn renderer_owned_mode(mode: u8) -> bool {
    cfg!(feature = "independent-presenter")
        && weasel_core::render_backend::renderer_owned_mode(mode)
}

impl ExternalPresenter {
    pub fn submit(
        &mut self,
        content: &FrameContent,
        status: &FrameStatus,
        style: &Style,
        request: ExternalDrawRequest,
    ) -> bool {
        #[cfg(feature = "independent-presenter")]
        return self.inner.submit(content, status, style, request);
        #[cfg(not(feature = "independent-presenter"))]
        {
            let _ = (content, status, style, request);
            false
        }
    }
    pub fn hide(&mut self) {
        #[cfg(feature = "independent-presenter")]
        self.inner.hide();
    }
    pub fn shown(&self) -> bool {
        #[cfg(feature = "independent-presenter")]
        return self.inner.shown().is_some_and(|s| s.visible);
        #[cfg(not(feature = "independent-presenter"))]
        false
    }
    pub fn reversed(&self) -> bool {
        #[cfg(feature = "independent-presenter")]
        return self.inner.shown().is_some_and(|s| s.visible && s.reversed);
        #[cfg(not(feature = "independent-presenter"))]
        false
    }
    pub fn take_action(&mut self) -> ExternalAction {
        #[cfg(feature = "independent-presenter")]
        return self.inner.take_action();
        #[cfg(not(feature = "independent-presenter"))]
        ExternalAction {
            action: weasel_core::candidate::frame::CandidateAction::None,
            index: 0,
        }
    }
}
