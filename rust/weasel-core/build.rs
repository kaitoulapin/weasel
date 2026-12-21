use std::fmt::Write as _;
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

    let source_path = "fields.inc";
    println!("cargo:rerun-if-changed={source_path}");
    let source = fs::read_to_string(source_path).expect("read the shared ABI field list");
    let mut declaration =
        String::from("#[repr(C)]\n#[derive(Clone, Copy)]\npub struct RawValues {\n");
    let mut lift = String::from(
        "impl From<RawValues> for StyleValues {\nfn from(v: RawValues) -> Self { Self {\n",
    );
    let mut lower = String::from(
        "impl From<&StyleValues> for RawValues {\nfn from(v: &StyleValues) -> Self { Self {\n",
    );
    for line in source.lines().filter(|line| line.starts_with("STYLE_")) {
        let (kind, rest) = line.split_once('(').expect("STYLE_KIND(field)");
        let field = rest.strip_suffix(')').expect("closing parenthesis");
        let (up, down) = match kind {
            "STYLE_FLAG" => (format!("v.{field} != 0"), format!("i32::from(v.{field})")),
            "STYLE_COLOR" => (
                format!("u32::from_ne_bytes(v.{field}.to_ne_bytes())"),
                format!("i32::from_ne_bytes(v.{field}.to_ne_bytes())"),
            ),
            "STYLE_INT" | "STYLE_ENUM" => (format!("v.{field}"), format!("v.{field}")),
            _ => panic!("unknown ABI field kind: {kind}"),
        };
        writeln!(declaration, "pub {field}: i32,").unwrap();
        writeln!(lift, "{field}: {up},").unwrap();
        writeln!(lower, "{field}: {down},").unwrap();
    }
    declaration.push_str("}\n");
    lift.push_str("} } }\n");
    lower.push_str("} } }\n");
    declaration.push_str(&lift);
    declaration.push_str(&lower);
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    fs::write(out.join("style_values.rs"), declaration).expect("write ABI projection");
}
