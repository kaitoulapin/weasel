use std::fmt::Write as _;
use std::{collections::BTreeMap, env, fs, path::PathBuf};

#[path = "../version.rs"]
mod version;

fn main() {
    version::check();
    let field_path = "fields.inc";
    let archive_path = "../../include/weasel_style_archive_fields.inc";
    println!("cargo:rerun-if-changed={field_path}");
    println!("cargo:rerun-if-changed={archive_path}");
    let source = fs::read_to_string(field_path).expect("read shared style field list");
    let fields: BTreeMap<_, _> = source
        .lines()
        .filter(|line| line.starts_with("STYLE_"))
        .map(|line| {
            let (kind, rest) = line.split_once('(').expect("STYLE_KIND(field)");
            (rest.strip_suffix(')').expect("closing parenthesis"), kind)
        })
        .collect();
    let archive = fs::read_to_string(archive_path).expect("read archive field order");
    let mut implementation = String::from(
        "impl Style {\npub fn encode_archive(&self) -> Vec<u16> {\nuse crate::archive::{self, StyleField};\narchive::encode_style(&[\n",
    );
    for line in archive
        .lines()
        .filter(|line| line.starts_with("ARCHIVE_FIELD("))
    {
        let field = line
            .strip_prefix("ARCHIVE_FIELD(")
            .and_then(|line| line.strip_suffix(')'))
            .unwrap();
        let value = match fields.get(field).copied() {
            Some("STYLE_FLAG") => format!("StyleField::Number(i32::from(self.values.{field}))"),
            Some("STYLE_COLOR") => {
                format!("StyleField::Number(i32::from_ne_bytes(self.values.{field}.to_ne_bytes()))")
            }
            Some("STYLE_INT" | "STYLE_ENUM") => format!("StyleField::Number(self.values.{field})"),
            None if field == "client_caps" => "StyleField::Number(self.client_caps)".into(),
            None => format!("StyleField::Text(&self.{field})"),
            Some(kind) => panic!("unsupported archive field {field}: {kind}"),
        };
        writeln!(implementation, "{value},").unwrap();
    }
    implementation.push_str("])\n}\n}\n");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    let icons = weasel_resource_build::Catalog::for_cargo().expect("load shared icons");
    fs::write(out.join("icon_ids.rs"), icons.rust_constants()).expect("write icon IDs");
    fs::write(out.join("style_archive.rs"), implementation)
        .expect("write style archive projection");
    #[cfg(feature = "native-localization")]
    weasel_localization_build::generate(&out);
}
