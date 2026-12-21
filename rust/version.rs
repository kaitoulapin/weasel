/// Repository VERSION is authoritative. Cargo needs a literal workspace
/// version for dependency resolution, so update it explicitly before building.
pub fn check() {
    println!("cargo:rerun-if-changed=../../VERSION");
    let repository = include_str!("../VERSION").trim();
    let package = std::env::var("CARGO_PKG_VERSION").expect("Cargo package version");
    assert_eq!(
        package, repository,
        "Rust workspace version does not match VERSION; run xmake sync-version"
    );
}
