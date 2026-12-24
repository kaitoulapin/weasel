//! Compile static Fluent messages into NUL-terminated UTF-16 for Win32/COM.
use fluent_bundle::{FluentBundle, FluentResource};
use std::{fmt::Write as _, fs, path::Path};

pub fn generate(out: &Path) {
    let manifest = "native-messages.inc";
    println!("cargo:rerun-if-changed={manifest}");
    let manifest = fs::read_to_string(manifest).expect("read native message IDs");
    let ids: Vec<_> = manifest
        .lines()
        .filter_map(|line| line.strip_prefix("NATIVE_MESSAGE("))
        .map(|line| {
            line.split_once(", \"")
                .unwrap()
                .1
                .strip_suffix("\")")
                .unwrap()
        })
        .collect();
    let mut result = String::from(
        "#[derive(Clone, Copy, Debug, PartialEq, Eq)]\n#[repr(usize)]\npub enum NativeMessage {\n",
    );
    for id in &ids {
        let name: String = id
            .strip_prefix("native-")
            .unwrap()
            .split('-')
            .map(|part| {
                let mut chars = part.chars();
                chars.next().unwrap().to_ascii_uppercase().to_string() + chars.as_str()
            })
            .collect();
        writeln!(result, "{name},").unwrap();
    }
    result.push_str("}\n");
    writeln!(
        result,
        "static NATIVE_TEXTS: [[&[u16]; {}]; 5] = [",
        ids.len()
    )
    .unwrap();
    for tag in ["en-US", "zh-Hans", "zh-Hant", "ja-JP", "ko-KR"] {
        let filename = format!("locales/{tag}.ftl");
        println!("cargo:rerun-if-changed={filename}");
        let source = fs::read_to_string(filename).expect("read Fluent catalog");
        let resource = FluentResource::try_new(source)
            .unwrap_or_else(|(_, errors)| panic!("invalid {tag} catalog: {errors:?}"));
        let mut bundle = FluentBundle::new(vec![tag.parse().expect("valid locale")]);
        bundle.set_use_isolating(false);
        bundle.add_resource(resource).expect("unique message IDs");
        result.push_str("[\n");
        for id in &ids {
            let pattern = bundle
                .get_message(id)
                .and_then(|message| message.value())
                .unwrap_or_else(|| panic!("missing native message {id} in {tag}"));
            let mut errors = Vec::new();
            let value = bundle.format_pattern(pattern, None, &mut errors);
            assert!(
                errors.is_empty() && !value.is_empty() && !value.contains('\0'),
                "invalid static native message {id} in {tag}: {errors:?}"
            );
            result.push_str("&[");
            for unit in value.encode_utf16().chain([0]) {
                write!(result, "{unit},").unwrap();
            }
            result.push_str("],\n");
        }
        result.push_str("],\n");
    }
    result.push_str("];\n");
    fs::write(out.join("native_texts.rs"), result).expect("write native localized text");
}
