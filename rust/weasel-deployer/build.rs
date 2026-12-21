use std::{env, fs, path::PathBuf};

fn main() {
    // Native object contents are not fingerprinted by cargo rustc's
    // -Clink-arg values. Xmake supplies the files that can change in place.
    const LINK_INPUTS: &str = "WEASEL_DEPLOYER_LINK_INPUTS";
    println!("cargo:rerun-if-env-changed={LINK_INPUTS}");
    if let Some(manifest) = env::var_os(LINK_INPUTS) {
        let manifest = PathBuf::from(manifest);
        println!("cargo:rerun-if-changed={}", manifest.display());
        let contents = fs::read_to_string(manifest).expect("read Deployer native link inputs");
        for input in contents.lines() {
            println!("cargo:rerun-if-changed={input}");
        }
    }
}
