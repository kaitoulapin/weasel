use std::io;
use weasel_platform::process::NamedMutex;

const INSTANCE_NAME: &str = "WeaselDeployerExclusiveMutex";

/// Exclusive configuration operation lock shared by the CLI and UI.
pub struct Exclusive {
    _guard: NamedMutex,
}

impl Exclusive {
    pub fn acquire() -> io::Result<Option<Self>> {
        let name: Vec<u16> = INSTANCE_NAME.encode_utf16().collect();
        Self::acquire_named(&name)
    }

    pub(crate) fn acquire_named(name: &[u16]) -> io::Result<Option<Self>> {
        Ok(NamedMutex::try_create(name)?.map(|guard| Self { _guard: guard }))
    }
}
