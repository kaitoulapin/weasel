//! Windows executable metadata for the Rust server's final Xmake link.
//! The RC source is generated, so the version macros remain the same ones
//! used by TSF, the installer and the package's Git build identity.
use serde::Deserialize;
use std::{collections::BTreeSet, fmt::Write as _, fs, io, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerResources {
    internal_name: String,
    original_filename: String,
    versions: Vec<VersionLocale>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VersionLocale {
    language: u16,
    comments: String,
    company_name: String,
    file_description: String,
    legal_copyright: String,
    product_name: String,
}

impl ServerResources {
    pub fn load(path: &Path) -> io::Result<Self> {
        let resources: Self = toml::from_str(&fs::read_to_string(path)?)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        resources.validate()?;
        Ok(resources)
    }

    fn validate(&self) -> io::Result<()> {
        let languages: BTreeSet<_> = self.versions.iter().map(|locale| locale.language).collect();
        if self.versions.len() != languages.len()
            || languages != BTreeSet::from([0x0804, 0x0404, 0x0409])
        {
            return Err(super::invalid(
                "Server metadata must contain a unique version entry for each existing language",
            ));
        }
        for locale in &self.versions {
            for value in [
                &self.internal_name,
                &self.original_filename,
                &locale.comments,
                &locale.company_name,
                &locale.file_description,
                &locale.legal_copyright,
                &locale.product_name,
            ] {
                if value.is_empty() || value.chars().any(char::is_control) {
                    return Err(super::invalid("empty or invalid server version metadata"));
                }
            }
        }
        Ok(())
    }

    pub fn render_rc(&self) -> String {
        let mut output = String::from(concat!(
            "// Generated from weasel-rs/weasel-server/resources.toml. Do not edit.\n",
            "#pragma code_page(65001)\n",
            "#define WEASEL_STRINGIZE_INNER(x) #x\n",
            "#define WEASEL_STRINGIZE(x) WEASEL_STRINGIZE_INNER(x)\n",
        ));
        for locale in &self.versions {
            writeln!(
                output,
                "\nLANGUAGE {}, {}",
                locale.language & 0x3ff,
                locale.language >> 10
            )
            .unwrap();
            output.push_str(concat!(
                "1 VERSIONINFO\n",
                " FILEVERSION VERSION_MAJOR,VERSION_MINOR,VERSION_PATCH,VERSION_BUILD\n",
                " PRODUCTVERSION VERSION_MAJOR,VERSION_MINOR,VERSION_PATCH,VERSION_BUILD\n",
                " FILEFLAGSMASK 0x17L\n",
                "#ifdef _DEBUG\n",
                " FILEFLAGS 0x1L\n",
                "#else\n",
                " FILEFLAGS 0x0L\n",
                "#endif\n",
                " FILEOS 0x4L\n",
                " FILETYPE 0x1L\n",
                " FILESUBTYPE 0x0L\n",
                "BEGIN\n BLOCK \"StringFileInfo\"\n BEGIN\n",
            ));
            writeln!(output, "  BLOCK \"{:04x}04b0\"\n  BEGIN", locale.language).unwrap();
            for (name, value) in [
                ("Comments", &locale.comments),
                ("CompanyName", &locale.company_name),
                ("FileDescription", &locale.file_description),
                ("InternalName", &self.internal_name),
                ("LegalCopyright", &locale.legal_copyright),
                ("OriginalFilename", &self.original_filename),
                ("ProductName", &locale.product_name),
            ] {
                writeln!(output, "   VALUE \"{name}\", \"{}\"", rc_escape(value)).unwrap();
            }
            output.push_str(concat!(
                "   VALUE \"FileVersion\", WEASEL_STRINGIZE(FILE_VERSION)\n",
                "   VALUE \"ProductVersion\", WEASEL_STRINGIZE(PRODUCT_VERSION)\n",
                "  END\n END\n BLOCK \"VarFileInfo\"\n BEGIN\n",
            ));
            writeln!(
                output,
                "  VALUE \"Translation\", {:#06x}, 1200\n END\nEND",
                locale.language
            )
            .unwrap();
            // The existing executable has its icon groups in zh-Hans only.
            if locale.language == 0x0804 {
                output.push_str("#include <weasel_icons_server.rc.inc>\n");
            }
        }
        output
    }

    pub fn write_rc(&self, out: &Path) -> io::Result<()> {
        fs::write(out.join("weasel_server.rc"), self.render_rc())
    }
}

fn rc_escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\"\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_resources_and_matches_each_version_language() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../weasel-server/resources.toml");
        let rc = ServerResources::load(&path).unwrap().render_rc();
        assert_eq!(rc.matches("1 VERSIONINFO").count(), 3);
        assert_eq!(rc.matches("weasel_icons_server.rc.inc").count(), 1);
        assert!(rc.contains("BLOCK \"080404b0\""));
        assert!(rc.contains("BLOCK \"040404b0\""));
        assert!(rc.contains("BLOCK \"040904b0\""));
        assert_eq!(rc.matches("WEASEL_STRINGIZE(PRODUCT_VERSION)").count(), 3);
        assert!(!rc.contains("APPCAST"));
    }
}
