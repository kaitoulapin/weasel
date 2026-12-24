use std::{env, io, path::PathBuf};
use weasel_resource_build::{Catalog, ServerResources};

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let manifest = args.next().map(PathBuf::from);
    let server = args.next().map(PathBuf::from);
    let out = args.next().map(PathBuf::from);
    match (manifest, server, out, args.next()) {
        (Some(manifest), Some(server), Some(out), None) => {
            Catalog::load(&manifest)?.write_native(&out)?;
            ServerResources::load(&server)?.write_rc(&out)
        }
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage: weasel-resource-build <icons.toml> <server-resources.toml> <output-dir>",
        )),
    }
}
