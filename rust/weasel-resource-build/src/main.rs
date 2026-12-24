use std::{env, io, path::PathBuf};
use weasel_resource_build::Catalog;

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let manifest = args.next().map(PathBuf::from);
    let out = args.next().map(PathBuf::from);
    match (manifest, out, args.next()) {
        (Some(manifest), Some(out), None) => Catalog::load(&manifest)?.write_native(&out),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage: weasel-resource-build <icons.toml> <output-dir>",
        )),
    }
}
