//! Frontend source/version compatibility and the historical native test oracle.
use std::path::Path;
#[cfg(all(test, windows, feature = "config-api"))]
use std::{
    fs, io,
    io::Write,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
#[cfg(all(test, windows, feature = "config-api"))]
const BASE: &str = "build/.rabbit/weasel-base.custom.yaml";

/// An old or incomplete installation may have no Rabbit source. A cached
/// overlay alone must never activate Rabbit.
pub fn rabbit_source_available(shared: &Path, user: &Path) -> bool {
    user.join("rabbit.yaml").is_file() || shared.join("rabbit.yaml").is_file()
}

pub fn rabbit_version_valid(rabbit: Option<&str>, weasel: Option<&str>) -> bool {
    rabbit == Some("1") && weasel.is_some_and(|version| !version.is_empty())
}

/// Keep the source resource separate from any automatically applied user patch.
/// Its .custom suffix deliberately disables librime's automatic patch plugin.
#[cfg(all(test, windows, feature = "config-api"))]
fn prepare_base(shared: &Path, user: &Path) -> io::Result<()> {
    let bytes = match fs::read(user.join("weasel.yaml")) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::read(shared.join("weasel.yaml"))?
        }
        Err(error) => return Err(error),
    };
    let target = user.join(BASE);
    match fs::read(&target) {
        Ok(previous) if previous == bytes => return Ok(()),
        Ok(_) => {
            // Rime stores dependency timestamps in whole seconds.
            let previous = fs::metadata(&target)?
                .modified()?
                .duration_since(UNIX_EPOCH)
                .map_err(io::Error::other)?;
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(io::Error::other)?;
            if previous.as_secs() == now.as_secs() {
                std::thread::sleep(
                    Duration::from_secs(1) - Duration::from_nanos(u64::from(now.subsec_nanos()))
                        + Duration::from_millis(20),
                );
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let directory = target.parent().expect("base resource has a parent");
    fs::create_dir_all(directory)?;
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    temporary.write_all(&bytes)?;
    temporary.as_file().sync_all()?;
    temporary.persist(&target).map_err(|error| error.error)?;
    Ok(())
}

/// The native oracle consumes the configured engine cache, not the frontend's
/// independently published YAML. CI always declares the delivery lane.
#[cfg(all(test, windows, feature = "config-api"))]
pub(crate) fn native_cache_path(user: &Path, id: &str, schema: bool) -> std::path::PathBuf {
    let build = user.join("build");
    let binary = build.join(format!(
        "{id}.{}.bin",
        if schema { "schema" } else { "config" }
    ));
    let yaml = build.join(format!("{id}{}.yaml", if schema { ".schema" } else { "" }));
    match std::env::var("WEASEL_LIBRIME_DELIVERY").as_deref() {
        Ok("nightly") => binary,
        Ok("stable") => yaml,
        Ok(other) => panic!("unexpected delivery: {other}"),
        Err(_) if binary.is_file() => binary,
        Err(_) => yaml,
    }
}

/// Compile Rabbit using the same raw Weasel baseline and native Rime compiler
/// in both deployment paths. The caller must deploy weasel.yaml first.
/// Returns false when the native task reports failure or no output was created.
#[cfg(all(test, windows, feature = "config-api"))]
pub fn compile_rabbit(
    shared: &Path,
    user: &Path,
    deploy: impl FnOnce(&str, &str) -> rime_api::errors::Result<bool>,
) -> io::Result<bool> {
    prepare_base(shared, user)?;
    Ok(
        deploy("rabbit.yaml", "config_version").map_err(io::Error::other)?
            && native_cache_path(user, "rabbit", false).is_file(),
    )
}
