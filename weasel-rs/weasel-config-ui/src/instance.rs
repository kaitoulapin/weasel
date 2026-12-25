//! Settings page selection over the shared safe single-instance transport.
use crate::view::Page;
use std::io;
use weasel_ipc::activation::{self, session_id};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Request {
    Activate,
    Page(Page),
}

impl Request {
    pub(crate) fn encode(self) -> u8 {
        match self {
            Self::Activate => 0,
            Self::Page(Page::Maintenance) => 1,
            Self::Page(Page::Schemes) => 2,
            Self::Page(Page::Themes) => 3,
            Self::Page(Page::Dictionaries) => 4,
            Self::Page(Page::Behavior) => 5,
            #[cfg(feature = "vello")]
            Self::Page(Page::Experimental) => 6,
        }
    }

    fn decode(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Activate),
            1 => Some(Self::Page(Page::Maintenance)),
            2 => Some(Self::Page(Page::Schemes)),
            3 => Some(Self::Page(Page::Themes)),
            4 => Some(Self::Page(Page::Dictionaries)),
            5 => Some(Self::Page(Page::Behavior)),
            #[cfg(feature = "vello")]
            6 => Some(Self::Page(Page::Experimental)),
            _ => None,
        }
    }
}

pub(crate) type Start = activation::Start<Request>;

pub(crate) fn start(request: Request) -> io::Result<Start> {
    let session = session_id()?;
    let path = format!(r"\\.\pipe\Weasel.ConfigUI.v1.{session}");
    start_at(&path, session, request)
}

fn start_at(path: &str, session: u32, request: Request) -> io::Result<Start> {
    activation::start_at(path, session, request.encode(), Request::decode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        thread,
        time::{Duration, Instant},
    };

    #[test]
    fn accepts_only_page_activation_protocol() {
        for request in [
            Request::Activate,
            Request::Page(Page::Maintenance),
            Request::Page(Page::Schemes),
            Request::Page(Page::Themes),
            Request::Page(Page::Dictionaries),
            Request::Page(Page::Behavior),
            #[cfg(feature = "vello")]
            Request::Page(Page::Experimental),
        ] {
            assert_eq!(Request::decode(request.encode()), Some(request));
        }
        #[cfg(not(feature = "vello"))]
        assert_eq!(Request::decode(6), None);
        for byte in 7..=255 {
            assert_eq!(Request::decode(byte), None);
        }
    }

    #[test]
    fn concurrent_launcher_forwards_to_first_instance_and_releases_endpoint() {
        let id = session_id().unwrap();
        let path = format!(r"\\.\pipe\Weasel.ConfigUI.Test.{}.{id}", std::process::id());
        let Start::Primary(primary, requests) = start_at(&path, id, Request::Activate).unwrap()
        else {
            panic!("test pipe already exists");
        };
        for request in [
            Request::Page(Page::Themes),
            Request::Page(Page::Dictionaries),
            Request::Page(Page::Behavior),
            #[cfg(feature = "vello")]
            Request::Page(Page::Experimental),
            Request::Activate,
        ] {
            assert!(matches!(
                start_at(&path, id, request).unwrap(),
                Start::Forwarded
            ));
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                match requests.try_recv() {
                    Ok(received) => {
                        assert_eq!(received, request);
                        break;
                    }
                    Err(async_channel::TryRecvError::Empty) if Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(10))
                    }
                    Err(error) => panic!("forward was not received: {error}"),
                }
            }
        }
        drop(primary);
        assert!(matches!(
            start_at(&path, id, Request::Activate).unwrap(),
            Start::Primary(..)
        ));
    }
}
