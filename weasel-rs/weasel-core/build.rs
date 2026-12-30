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
    let mut decode = String::from(
        "/// Decode the fixed legacy style archive; the caller applies separate configuration extensions.\n\
         pub fn decode_archive(input: &[u16]) -> Result<Self, crate::archive::ArchiveError> {\n\
         let mut reader = crate::archive::reader::Reader::new(input)?;\n",
    );
    let mut decoded_values = Vec::new();
    let mut decoded_top = Vec::new();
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
        let expression = match fields.get(field).copied() {
            Some("STYLE_FLAG") => "reader.flag()?".into(),
            Some("STYLE_COLOR") => "u32::from_ne_bytes(reader.number()?.to_ne_bytes())".into(),
            Some("STYLE_INT") => "reader.number()?".into(),
            Some("STYLE_ENUM") => {
                let allowed = match field {
                    "layout_type" => "(0..=6).contains(&n)",
                    "align_type" | "hover_type" | "preedit_type" => "(0..=2).contains(&n)",
                    "antialias_mode" => "(-1..=3).contains(&n)",
                    _ => panic!("unknown archive enum {field}"),
                };
                format!("reader.enum_number(\"{field}\", |n| {allowed})?")
            }
            None if field == "client_caps" => "reader.number()?".into(),
            None => "reader.owned_text()?".into(),
            Some(kind) => panic!("unsupported archive field {field}: {kind}"),
        };
        writeln!(decode, "let {field} = {expression};").unwrap();
        if fields.contains_key(field) {
            decoded_values.push(field);
        } else {
            decoded_top.push(field);
        }
    }
    implementation.push_str("])\n}\n");
    decode.push_str("reader.finish()?;\nOk(Self { values: StyleValues {\n");
    for field in decoded_values {
        writeln!(decode, "{field},").unwrap();
    }
    decode.push_str("..StyleValues::default() },\n");
    for field in decoded_top {
        writeln!(decode, "{field},").unwrap();
    }
    decode.push_str("})\n}\n}\n");
    implementation.push_str(&decode);
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    let icons = weasel_resource_build::Catalog::for_cargo().expect("load shared icons");
    fs::write(out.join("icon_ids.rs"), icons.rust_constants()).expect("write icon IDs");
    fs::write(out.join("style_archive.rs"), implementation)
        .expect("write style archive projection");
    #[cfg(feature = "native-localization")]
    weasel_localization_build::generate(&out);
}
