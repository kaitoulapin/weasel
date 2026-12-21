use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    os::windows::process::CommandExt as _,
    path::{Path, PathBuf},
    process::{Command, Output},
};

pub type Result<T> = std::result::Result<T, String>;

#[derive(Clone)]
pub struct Cli(PathBuf);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Slot {
    Light,
    Dark,
}

impl Slot {
    pub fn arg(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "浅色",
            Self::Dark => "深色",
        }
    }
}

pub struct Schemes {
    pub installed: Vec<Entry>,
    pub enabled: Vec<String>,
}

pub struct Themes {
    pub installed: Vec<Entry>,
    pub current: Vec<Entry>,
}

impl Cli {
    pub fn beside(executable: &Path) -> Self {
        Self(executable.with_file_name("weasel-config.exe"))
    }

    fn run(&self, args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> Result<String> {
        // Never use PATH or a shell: the CLI resolves its data beside itself,
        // and IDs/file names must remain separate arguments, not expressions.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let output = Command::new(&self.0)
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|err| {
                if err.kind() == std::io::ErrorKind::NotFound && !self.0.is_file() {
                    format!("同目录缺少 weasel-config.exe。请从 Xmake 生成的 output 目录启动设置工具。\n{}", self.0.display())
                } else {
                    format!("无法启动 weasel-config.exe：{err}\n{}", self.0.display())
                }
            })?;
        decode(output)
    }

    pub fn schemes(&self) -> Result<Schemes> {
        Ok(Schemes {
            installed: entries(&self.run(["schema", "list"])?)?,
            enabled: names(&self.run(["schema", "selected"])?)?,
        })
    }

    pub fn set_schemes(&self, ids: &[String]) -> Result<()> {
        if ids.is_empty() {
            return Err("至少启用一个输入方案。".into());
        }
        let mut args: Vec<OsString> = ["schema", "set", "--"].map(OsString::from).into();
        args.extend(ids.iter().map(OsString::from));
        self.run(args).map(drop)
    }

    pub fn themes(&self) -> Result<Themes> {
        Ok(Themes {
            installed: entries(&self.run(["theme", "list"])?)?,
            current: entries(&self.run(["theme", "show"])?)?,
        })
    }

    pub fn set_theme(&self, slot: Slot, id: &str) -> Result<()> {
        self.run(["theme", "set", slot.arg(), "--", id]).map(drop)
    }

    pub fn dictionaries(&self) -> Result<Vec<String>> {
        names(&self.run(["dict", "list"])?)
    }

    pub fn backup(&self, name: &str) -> Result<String> {
        self.run(["dict", "backup", "--", name])
    }

    pub fn export(&self, name: &str, file: &Path) -> Result<String> {
        self.run([
            OsStr::new("dict"),
            OsStr::new("export"),
            OsStr::new("--"),
            OsStr::new(name),
            file.as_os_str(),
        ])
    }

    pub fn maintenance_job(&self, command: &'static str) -> Result<()> {
        self.run([command]).map(drop)
    }
}

fn decode(output: Output) -> Result<String> {
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        let details = error.trim();
        return Err(if details.is_empty() {
            format!(
                "配置命令失败（{}）。请确认 DLL 与 CLI 匹配。",
                output.status
            )
        } else {
            details.to_owned()
        });
    }
    String::from_utf8(output.stdout)
        .map(|s| s.trim_end_matches(['\r', '\n']).to_owned())
        .map_err(|err| format!("配置命令返回了非 UTF-8 文本：{err}"))
}

fn entries(text: &str) -> Result<Vec<Entry>> {
    let mut seen = HashSet::new();
    text.lines()
        .map(|line| {
            let (id, label) = line
                .split_once('\t')
                .ok_or("配置命令没有返回预期的 TSV。")?;
            if id.is_empty() || !seen.insert(id) {
                return Err("配置列表含空 ID 或重复 ID。".into());
            }
            Ok(Entry {
                id: id.into(),
                label: label.into(),
            })
        })
        .collect()
}

fn names(text: &str) -> Result<Vec<String>> {
    let mut seen = HashSet::new();
    text.lines()
        .map(|id| {
            if id.is_empty() || id.contains('\t') || !seen.insert(id) {
                return Err("配置命令没有返回预期的名称列表。".into());
            }
            Ok(id.into())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::ExitStatusExt as _;

    #[test]
    fn parses_redirected_cli_output_without_losing_order_or_unicode() {
        assert_eq!(
            entries("wubi\t五笔\r\nluna\t朙月拼音").unwrap()[1].label,
            "朙月拼音"
        );
        assert_eq!(names("wubi\r\nluna").unwrap(), ["wubi", "luna"]);
        assert!(entries("").unwrap().is_empty());
        assert!(entries("wubi 五笔").is_err());
        assert!(entries("wubi\t甲\nwubi\t乙").is_err());
    }

    #[test]
    fn keeps_cli_failures_and_ignores_native_stderr_on_success() {
        for (code, expected) in [(0, Ok("wubi".into())), (1, Err("数据库已锁定".into()))] {
            let output = Output {
                status: std::process::ExitStatus::from_raw(code),
                stdout: b"wubi\r\n".to_vec(),
                stderr: "数据库已锁定\r\n".as_bytes().to_vec(),
            };
            assert_eq!(decode(output), expected);
        }
    }
}
