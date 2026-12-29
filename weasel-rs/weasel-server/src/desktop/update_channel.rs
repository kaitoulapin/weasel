use std::{
    ffi::CString,
    fs::File,
    io::{self, Read},
    path::Path,
};

const REPOSITORY: &str = "https://github.com/kaitoulapin/weasel";
const IDENTITY_FILE: &str = "metadata/rabbit-update.txt";

/// Keep the upstream preference values and the automatic stable-channel policy.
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

    pub(super) fn releases_page(self) -> String {
        let suffix = match self {
            Self::Release => "releases/latest",
            Self::Testing => "releases/tag/latest",
        };
        format!("{REPOSITORY}/{suffix}")
    }
}

/// Packaging, not the current input schema or registry, identifies the bundle.
/// Only variants actually published by Rabbit CI are eligible for updates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct UpdateTarget {
    arch: &'static str,
    flavor: &'static str,
    variant: &'static str,
    kind: &'static str,
}

impl UpdateTarget {
    fn parse(text: &str, native_arch: &str) -> Option<Self> {
        let mut lines = text.lines();
        if lines.next()? != "rabbit-update-v1" {
            return None;
        }
        let arch = match lines.next()? {
            "x64" if native_arch == "x86_64" => "x64",
            "arm64" if native_arch == "aarch64" => "arm64",
            _ => return None,
        };
        let flavor = match lines.next()? {
            "origin" => "origin",
            "ice" => "ice",
            _ => return None,
        };
        let variant = match lines.next()? {
            "classic" => "classic",
            "independent-vello-gpu" if arch == "x64" => "independent-vello-gpu",
            _ => return None,
        };
        let kind = match lines.next()? {
            "installer" => "installer",
            "portable" => "portable",
            _ => return None,
        };
        if lines.next().is_some() {
            return None;
        }
        Some(Self {
            arch,
            flavor,
            variant,
            kind,
        })
    }

    pub(super) fn load(root: &Path) -> io::Result<Option<Self>> {
        let file = match File::open(root.join(IDENTITY_FILE)) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        if file.metadata()?.len() > 256 {
            return Ok(None);
        }
        let mut text = String::new();
        file.take(257).read_to_string(&mut text)?;
        Ok(Self::parse(&text, std::env::consts::ARCH))
    }

    /// Experimental packages are only distributed on Nightly. Never offer a
    /// stable Classic installer to replace one.
    pub(super) fn channel(self, preference: UpdateChannel) -> UpdateChannel {
        if self.variant == "classic" {
            preference
        } else {
            UpdateChannel::Testing
        }
    }

    pub(super) fn feed(self, preference: UpdateChannel) -> CString {
        let path = match self.channel(preference) {
            UpdateChannel::Release => "releases/latest/download",
            UpdateChannel::Testing => "releases/download/latest",
        };
        CString::new(format!(
            "{REPOSITORY}/{path}/appcast-{}-{}-{}-{}.xml",
            self.arch, self.variant, self.flavor, self.kind
        ))
        .expect("validated update identity contains no NUL")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(
        arch: &str,
        flavor: &str,
        variant: &str,
        kind: &str,
        native: &str,
    ) -> Option<UpdateTarget> {
        UpdateTarget::parse(
            &format!("rabbit-update-v1\n{arch}\n{flavor}\n{variant}\n{kind}\n"),
            native,
        )
    }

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
        assert_eq!(
            UpdateChannel::startup(false, testing),
            UpdateChannel::Release
        );
        assert_eq!(
            UpdateChannel::startup(true, testing),
            UpdateChannel::Testing
        );
    }

    #[test]
    fn missing_package_identity_has_a_safe_manual_page() {
        let root =
            std::env::temp_dir().join(format!("rabbit-missing-update-{}", std::process::id()));
        assert_eq!(UpdateTarget::load(&root).unwrap(), None);
        assert_eq!(
            UpdateChannel::Release.releases_page(),
            format!("{REPOSITORY}/releases/latest")
        );
        assert_eq!(
            UpdateChannel::Testing.releases_page(),
            format!("{REPOSITORY}/releases/tag/latest")
        );
    }

    #[test]
    fn feed_preserves_arch_flavor_variant_and_distribution_kind() {
        for (arch, native) in [("x64", "x86_64"), ("arm64", "aarch64")] {
            for flavor in ["origin", "ice"] {
                for kind in ["installer", "portable"] {
                    let t = target(arch, flavor, "classic", kind, native).unwrap();
                    for (channel, path) in [
                        (UpdateChannel::Release, "releases/latest/download"),
                        (UpdateChannel::Testing, "releases/download/latest"),
                    ] {
                        assert_eq!(
                            t.feed(channel).to_str().unwrap(),
                            format!(
                                "{REPOSITORY}/{path}/appcast-{arch}-classic-{flavor}-{kind}.xml"
                            )
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn experimental_never_crosses_to_classic_or_stable() {
        for flavor in ["origin", "ice"] {
            for kind in ["installer", "portable"] {
                let t = target("x64", flavor, "independent-vello-gpu", kind, "x86_64").unwrap();
                let stable = t.feed(UpdateChannel::Release);
                assert_eq!(stable, t.feed(UpdateChannel::Testing));
                assert_eq!(
                    stable.to_str().unwrap(),
                    format!(
                        "{REPOSITORY}/releases/download/latest/appcast-x64-independent-vello-gpu-{flavor}-{kind}.xml"
                    )
                );
            }
        }
    }

    #[test]
    fn unknown_unpublished_and_cross_arch_packages_fail_closed() {
        for (arch, native, variant) in [
            ("x64", "aarch64", "classic"),
            ("x86", "x86", "classic"),
            ("arm64", "aarch64", "independent-vello-gpu"),
            ("x64", "x86_64", "independent"),
            ("x64", "x86_64", "independent-vello-gpu-tsf-diagnostics"),
            ("x64", "x86_64", "tsf-diagnostics"),
        ] {
            assert!(target(arch, "origin", variant, "installer", native).is_none());
        }
        assert!(target("x64", "custom", "classic", "installer", "x86_64").is_none());
        assert!(target("x64", "ice", "classic", "unknown", "x86_64").is_none());
        assert!(
            UpdateTarget::parse(
                "rabbit-update-v1\nx64\norigin\nclassic\ninstaller\nextra",
                "x86_64"
            )
            .is_none()
        );
    }
}
