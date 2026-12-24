use std::ffi::CStr;

/// Preserve the original two appcast paths, using HTTPS rather than their
/// historical unencrypted HTTP spelling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum UpdateChannel {
    Release,
    Testing,
}

impl UpdateChannel {
    pub(super) fn from_preference(preference: Option<&str>) -> Self {
        if preference == Some("testing") {
            Self::Testing
        } else {
            Self::Release
        }
    }

    pub(super) fn startup(manual_check: bool, preference: Self) -> Self {
        if manual_check {
            preference
        } else {
            Self::Release
        }
    }

    pub(super) fn feed(self) -> &'static CStr {
        match self {
            Self::Release => c"https://rime.github.io/release/weasel/appcast.xml",
            Self::Testing => c"https://rime.github.io/testing/weasel/appcast.xml",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_and_manual_checks_preserve_channel_selection() {
        assert_eq!(UpdateChannel::from_preference(None), UpdateChannel::Release);
        assert_eq!(
            UpdateChannel::from_preference(Some("release")),
            UpdateChannel::Release
        );
        assert_eq!(
            UpdateChannel::from_preference(Some("other")),
            UpdateChannel::Release
        );
        let testing = UpdateChannel::from_preference(Some("testing"));
        assert_eq!(testing, UpdateChannel::Testing);
        assert_eq!(
            UpdateChannel::startup(false, testing),
            UpdateChannel::Release
        );
        assert_eq!(
            UpdateChannel::startup(true, testing),
            UpdateChannel::Testing
        );
        assert_eq!(
            testing.feed(),
            c"https://rime.github.io/testing/weasel/appcast.xml"
        );
        assert_eq!(
            UpdateChannel::Release.feed(),
            c"https://rime.github.io/release/weasel/appcast.xml"
        );
    }
}
