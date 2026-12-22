#![windows_subsystem = "console"]
#![deny(unsafe_op_in_unsafe_fn)]

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{self, IsTerminal, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::null;
use std::sync::atomic::{AtomicBool, Ordering};

use clap::{Parser, Subcommand, ValueEnum};
use unicode_width::UnicodeWidthStr;
use weasel_config::{
    Config, Folder, SwitcherDetails, ThemeEdit, ThemeSlot, UiLanguage, color_keys,
    language_profile::{self, InputProfile, ProfileOperation},
    maintenance_cli::{Exclusive, Maintenance, pipe_name, version},
    preferences, style_fields,
};
use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler};
use windows_sys::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, OpenEventW, SetEvent, WaitForSingleObject,
};

#[derive(Parser)]
#[command(name = "weasel-config", version = version(), about = "Configure, deploy and maintain Weasel")]
struct Cli {
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Rebuild the installed Rime workspace and Weasel configuration.
    Deploy,
    /// Synchronize Rime user data and wait for the worker to finish.
    Sync,
    /// List, back up, restore, export or import user dictionaries.
    Dict {
        #[command(subcommand)]
        command: Dictionary,
    },
    /// Control which input schemes appear in the switcher.
    Schema {
        #[command(subcommand)]
        command: Schemes,
    },
    /// Inspect or configure candidate-panel color presets.
    Theme {
        #[command(subcommand)]
        command: Theme,
    },
    /// Inspect or change the global candidate-window style.
    Style {
        #[command(subcommand)]
        command: Style,
    },
    /// Resolve or open Weasel's user, program and log directories.
    Folder {
        #[command(subcommand)]
        command: FolderCommand,
    },
    /// Inspect or change the current user's Rime data directory.
    UserDir {
        #[command(subcommand)]
        command: UserDirectory,
    },
    /// Inspect or change Weasel's display language.
    Language {
        #[command(subcommand)]
        command: DisplayLanguage,
    },
    /// Configure automatic update checks for the current user.
    Update {
        #[command(subcommand)]
        command: UpdateCommand,
    },
    /// Configure the TSF keyboard open/close behavior (usually Ctrl+Space).
    InputToggle {
        #[command(subcommand)]
        command: InputToggleCommand,
    },
    /// Inspect or manage Windows input profiles for the current user.
    Profile {
        #[command(subcommand)]
        command: ProfileCommand,
    },
    /// Register or unregister the system-wide Weasel text service (administrator).
    Setup {
        #[arg(long, hide = true)]
        elevated: bool,
        #[command(subcommand)]
        command: SetupCommand,
    },
    /// Send maintenance requests to the running Weasel service.
    Maintenance {
        #[command(subcommand)]
        command: MaintenanceAction,
    },
}

#[derive(Subcommand)]
enum Dictionary {
    /// List user dictionary names.
    List,
    /// Write a native user dictionary snapshot.
    Backup { name: String },
    /// Restore a native user dictionary snapshot.
    Restore { file: String },
    /// Export a dictionary as text.
    Export { name: String, file: String },
    /// Import entries from a text file.
    Import { name: String, file: String },
}

#[derive(Subcommand)]
enum Schemes {
    /// List installed scheme IDs and names.
    List,
    /// Print enabled scheme IDs in switcher order.
    Selected,
    /// Show an installed scheme's name, enabled state, author and description.
    Show { id: String },
    /// Show the configured scheme-switcher shortcuts.
    Hotkeys,
    /// Replace the enabled list, in this order, and deploy the workspace.
    Set {
        #[arg(required = true, num_args = 1..)]
        ids: Vec<String>,
    },
}

#[derive(Subcommand)]
enum Theme {
    /// List available theme IDs and names.
    List,
    /// Show the configured global light and dark presets.
    Show,
    /// Change one preset without modifying the other.
    Set { mode: ThemeMode, id: String },
    /// Inspect or change individual color fields in an existing preset.
    Color {
        #[command(subcommand)]
        command: ThemeColor,
    },
}

#[derive(Subcommand)]
enum ThemeColor {
    /// List configured color values and the preset's channel order.
    List { id: String },
    /// Print one configured color value, or (inherited) if absent.
    Get {
        id: String,
        #[arg(value_parser = parse_color_key)]
        key: String,
    },
    /// Set one color using the preset's channel order or a system.* color.
    Set {
        id: String,
        #[arg(value_parser = parse_color_key)]
        key: String,
        value: String,
    },
}

fn parse_color_key(key: &str) -> std::result::Result<String, String> {
    if color_keys().any(|allowed| allowed == key) {
        Ok(key.to_owned())
    } else {
        Err(format!("unknown preset color field: {key}"))
    }
}

#[derive(Subcommand)]
enum Style {
    /// List all supported global style fields and configured values.
    List,
    /// Print a single global style field.
    Get {
        #[arg(value_parser = parse_style_key)]
        key: String,
    },
    /// Set one global style field and redeploy.
    Set {
        #[arg(value_parser = parse_style_key)]
        key: String,
        #[arg(allow_hyphen_values = true)]
        value: String,
    },
}

fn parse_style_key(key: &str) -> std::result::Result<String, String> {
    if style_fields().any(|field| field.key == key) {
        Ok(key.to_owned())
    } else {
        Err(format!("unknown global style field: {key}"))
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum ProfileLanguage {
    Hans,
    Hant,
    Hongkong,
    Macau,
    Singapore,
}
impl From<ProfileLanguage> for InputProfile {
    fn from(value: ProfileLanguage) -> Self {
        match value {
            ProfileLanguage::Hans => Self::Hans,
            ProfileLanguage::Hant => Self::Hant,
            ProfileLanguage::Hongkong => Self::Hongkong,
            ProfileLanguage::Macau => Self::Macau,
            ProfileLanguage::Singapore => Self::Singapore,
        }
    }
}

#[derive(Subcommand)]
enum SetupCommand {
    /// Install the native TSF components and select the Windows input profile.
    Install {
        #[arg(long, value_enum)]
        language: ProfileLanguage,
    },
    /// Unregister the text service and remove its system DLLs.
    Uninstall,
}

unsafe extern "C" {
    fn weasel_setup_is_admin() -> i32;
    fn weasel_setup_elevate(arguments: *const u16) -> i32;
    fn weasel_setup_register(language: u16, installing: i32, clean_legacy: i32) -> i32;
    fn weasel_setup_saved_language() -> u16;
}

impl ProfileLanguage {
    const fn native_name(self) -> &'static str {
        match self {
            Self::Hans => "hans",
            Self::Hant => "hant",
            Self::Hongkong => "hongkong",
            Self::Macau => "macau",
            Self::Singapore => "singapore",
        }
    }

    const fn langid(self) -> u16 {
        match self {
            Self::Hans => 0x0804,
            Self::Hant => 0x0404,
            Self::Hongkong => 0x0c04,
            Self::Macau => 0x1404,
            Self::Singapore => 0x1004,
        }
    }

    const fn from_langid(language: u16) -> Self {
        match language {
            0x0404 => Self::Hant,
            0x0c04 => Self::Hongkong,
            0x1404 => Self::Macau,
            0x1004 => Self::Singapore,
            _ => Self::Hans,
        }
    }
}

impl SetupCommand {
    fn elevated_arguments(&self) -> String {
        match self {
            Self::Install { language } => {
                format!(
                    "setup --elevated install --language {}",
                    language.native_name()
                )
            }
            Self::Uninstall => "setup --elevated uninstall".into(),
        }
    }

    fn execute(&self, elevated: bool) -> Result<i32> {
        if let Self::Install { language } = self {
            language_profile::validate_setup_profile((*language).into())?;
        }
        // SAFETY: the native function checks membership without retaining handles.
        match unsafe { weasel_setup_is_admin() } {
            1 => {}
            0 if !elevated => {
                let arguments: Vec<u16> = self
                    .elevated_arguments()
                    .encode_utf16()
                    .chain([0])
                    .collect();
                // SAFETY: only a fixed, terminated command for this executable is passed.
                let code = unsafe { weasel_setup_elevate(arguments.as_ptr()) };
                if code != 0 {
                    return Err(format!("elevated text service setup failed ({code})").into());
                }
                if let Self::Install { language } = self {
                    language_profile::ensure_setup_profile((*language).into())?;
                }
                return Ok(0);
            }
            _ => return Err("administrator permission is required for text service setup".into()),
        }

        let code = match self {
            Self::Install { language } => {
                // SAFETY: validated LANGID and integer flags; the native boundary
                // balances COM and catches C++ exceptions.
                let code = unsafe { weasel_setup_register(language.langid(), 1, 0) };
                if code == 0 {
                    language_profile::execute_setup((*language).into(), false)?;
                    language_profile::ensure_setup_profile((*language).into())?;
                }
                code
            }
            Self::Uninstall => {
                // SAFETY: read-only native registry lookup with a fixed fallback.
                let language =
                    ProfileLanguage::from_langid(unsafe { weasel_setup_saved_language() });
                let cleanup = language_profile::execute_setup(language.into(), true);
                // SAFETY: native setup owns the system DLL and COM lifecycle.
                // Do not delete legacy IMM files unless its profile cleanup succeeded.
                let code = unsafe {
                    weasel_setup_register(language.langid(), 0, i32::from(cleanup.is_ok()))
                };
                cleanup?;
                code
            }
        };
        if code != 0 {
            return Err(format!("native text service setup failed ({code})").into());
        }
        Ok(0)
    }
}

#[derive(Subcommand)]
enum ProfileCommand {
    /// List configured Windows input methods and the default override.
    List,
    /// Enable Weasel TSF. An explicit --language may also add that language.
    Enable {
        #[arg(long, value_enum)]
        language: Option<ProfileLanguage>,
    },
    /// Disable Weasel TSF profiles for the current user.
    Disable {
        /// Allow Windows to remove a language whose last input method is Weasel.
        #[arg(long)]
        remove_language: bool,
    },
    /// Installer: enable a registered TSF profile and migrate legacy IMM settings.
    Install {
        #[arg(long, value_enum)]
        language: ProfileLanguage,
    },
    /// Installer: remove Weasel input profiles and legacy IMM registration.
    Uninstall {
        #[arg(long, value_enum)]
        language: ProfileLanguage,
    },
    /// Replace enabled legacy Weasel IMM profiles with TSF.
    Migrate {
        /// Print the migration plan without changing Windows settings.
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
enum FolderCommand {
    /// Print the resolved directory path without opening or creating it.
    Path { folder: FolderName },
    /// Open the directory in File Explorer.
    Open { folder: FolderName },
}

#[derive(Subcommand)]
enum UserDirectory {
    /// Print the effective user directory.
    Get,
    /// Set an absolute user directory. Restart WeaselServer afterward; data is not moved.
    Set { path: PathBuf },
    /// Use the default APPDATA directory. Restart WeaselServer afterward.
    Reset,
}

#[derive(Subcommand)]
enum UpdateCommand {
    /// Print the saved update preference (enabled or disabled).
    Status,
    /// Enable automatic update checks. Restart WeaselServer to apply.
    Enable,
    /// Disable automatic update checks. Restart WeaselServer to apply.
    Disable,
    /// Inspect or choose the channel used for manual update checks.
    Channel {
        #[command(subcommand)]
        command: UpdateChannelCommand,
    },
}

#[derive(Subcommand)]
enum UpdateChannelCommand {
    /// Print release (the default) or testing.
    Get,
    /// Select the feed for the next manual update check.
    Set {
        #[arg(value_enum)]
        channel: UpdateChannel,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum UpdateChannel {
    Release,
    Testing,
}

impl From<UpdateChannel> for preferences::UpdateChannel {
    fn from(value: UpdateChannel) -> Self {
        match value {
            UpdateChannel::Release => Self::Release,
            UpdateChannel::Testing => Self::Testing,
        }
    }
}

#[derive(Subcommand)]
enum InputToggleCommand {
    /// Print ascii (Rime mode) or ime (TSF keyboard state).
    Get,
    /// Change the open/close behavior. Refocus the target application to apply.
    Set {
        #[arg(value_enum)]
        mode: InputToggle,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum InputToggle {
    /// Keep TSF active and toggle Rime's ASCII mode (default).
    Ascii,
    /// Open or close the TSF keyboard itself.
    Ime,
}

impl From<InputToggle> for preferences::InputToggleMode {
    fn from(value: InputToggle) -> Self {
        match value {
            InputToggle::Ascii => Self::Ascii,
            InputToggle::Ime => Self::Ime,
        }
    }
}

#[derive(Subcommand)]
enum DisplayLanguage {
    /// Print the saved language, or system for automatic selection.
    Get,
    /// Print the effective locale used by the configuration UI.
    Effective,
    /// Set a display language or follow the system.
    Set {
        #[arg(value_enum, ignore_case = true)]
        language: DisplayLocale,
    },
    /// Follow the Windows display language.
    Reset,
}

#[derive(Clone, Copy, ValueEnum)]
enum DisplayLocale {
    System,
    #[value(name = "en-US", alias = "en")]
    English,
    #[value(name = "zh-Hans", alias = "chs")]
    SimplifiedChinese,
    #[value(name = "zh-Hant", alias = "cht")]
    TraditionalChinese,
    #[value(name = "ja-JP", alias = "ja")]
    Japanese,
    #[value(name = "ko-KR", alias = "ko")]
    Korean,
}

impl From<DisplayLocale> for Option<UiLanguage> {
    fn from(value: DisplayLocale) -> Self {
        match value {
            DisplayLocale::System => None,
            DisplayLocale::English => Some(UiLanguage::English),
            DisplayLocale::SimplifiedChinese => Some(UiLanguage::SimplifiedChinese),
            DisplayLocale::TraditionalChinese => Some(UiLanguage::TraditionalChinese),
            DisplayLocale::Japanese => Some(UiLanguage::Japanese),
            DisplayLocale::Korean => Some(UiLanguage::Korean),
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum FolderName {
    User,
    Program,
    Log,
}

impl From<FolderName> for Folder {
    fn from(folder: FolderName) -> Self {
        match folder {
            FolderName::User => Self::User,
            FolderName::Program => Self::Program,
            FolderName::Log => Self::Log,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum ThemeMode {
    Light,
    Dark,
}

#[derive(Subcommand)]
enum MaintenanceAction {
    /// Hold maintenance in this terminal until Ctrl+C or 'leave'.
    Enter,
    /// Ask the service to resume normal operation.
    Leave,
    /// Run a program while holding the maintenance lock, then resume the service.
    Run {
        #[arg(last = true, required = true, value_name = "PROGRAM [ARGS...]")]
        program: Vec<OsString>,
    },
}

fn main() {
    // Help and invalid arguments finish here before any profile or IPC access.
    let code = match execute(Cli::parse().command) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("weasel-config: {error}");
            1
        }
    };
    // All maintenance guards were dropped inside execute; preserve Win32 exit codes.
    std::process::exit(code);
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn execute(action: Action) -> Result<i32> {
    match &action {
        Action::Setup { command, elevated } => return command.execute(*elevated),
        Action::Profile {
            command: ProfileCommand::Install { language },
        } => {
            return Ok(language_profile::execute_setup((*language).into(), false)?);
        }
        Action::Profile {
            command: ProfileCommand::Uninstall { language },
        } => {
            return Ok(language_profile::execute_setup((*language).into(), true)?);
        }
        _ => {}
    }
    if !matches!(action, Action::Maintenance { .. }) {
        let stdout = io::stdout();
        let format = if stdout.is_terminal() {
            ListFormat::Columns
        } else {
            ListFormat::Tsv
        };
        run_operation(action, Config, &mut stdout.lock(), format)?;
        return Ok(0);
    }
    // The foreground "enter" already holds the exclusive lock. "leave" signals
    // that owner, rather than racing a second maintenance transaction.
    if matches!(
        action,
        Action::Maintenance {
            command: MaintenanceAction::Leave
        }
    ) && ManualStop::signal(MANUAL_STOP)?
    {
        println!("Requested the foreground maintenance session to resume Weasel.");
        return Ok(0);
    }
    let Some(_exclusive) = Exclusive::acquire()? else {
        return Err("another Weasel deployer is running".into());
    };
    let maintenance = Maintenance::acquire(pipe_name()?)?
        .ok_or("another Weasel maintenance operation is running")?;
    match action {
        Action::Maintenance {
            command: MaintenanceAction::Enter,
        } => {
            hold_maintenance(maintenance)?;
        }
        Action::Maintenance {
            command: MaintenanceAction::Leave,
        } => {
            maintenance.leave_manual()?;
        }
        Action::Maintenance {
            command: MaintenanceAction::Run { program },
        } => {
            return run_program(maintenance, &program);
        }
        _ => unreachable!("profile operations are dispatched above"),
    }
    Ok(0)
}

#[derive(Clone, Copy)]
enum ListFormat {
    Columns,
    Tsv,
}

fn write_named_list(
    out: &mut impl Write,
    rows: &[(String, String)],
    format: ListFormat,
) -> io::Result<()> {
    if matches!(format, ListFormat::Tsv) {
        for (id, name) in rows {
            writeln!(out, "{id}\t{name}")?;
        }
        return Ok(());
    }

    // Terminal tab stops depend on the current column. Pad by displayed
    // Unicode width so the name starts in the same column for every ID.
    let width = rows.iter().map(|(id, _)| id.width()).max().unwrap_or(0);
    for (id, name) in rows {
        let padding = width - id.width() + 2;
        writeln!(out, "{id}{:padding$}{name}", "")?;
    }
    Ok(())
}

fn escape_tsv_value(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
}

fn write_scheme_details(
    out: &mut impl Write,
    details: &SwitcherDetails,
    id: &str,
    format: ListFormat,
) -> Result<()> {
    let entry = details
        .available
        .iter()
        .find(|entry| entry.schema.id == id)
        .ok_or_else(|| format!("unknown scheme: {id}"))?;
    let mut rows = vec![
        ("id".into(), entry.schema.id.clone()),
        ("name".into(), entry.schema.name.clone()),
        (
            "enabled".into(),
            details
                .enabled
                .iter()
                .any(|enabled| enabled == id)
                .to_string(),
        ),
        (
            "author".into(),
            entry
                .author
                .clone()
                .unwrap_or_else(|| "(not provided)".into()),
        ),
        (
            "description".into(),
            entry
                .description
                .clone()
                .unwrap_or_else(|| "(not provided)".into()),
        ),
    ];
    // Metadata can contain multiple authors or paragraphs. Preserve a single
    // record per TSV row without losing those original line breaks.
    if matches!(format, ListFormat::Tsv) {
        for (_, value) in &mut rows {
            *value = escape_tsv_value(value);
        }
    }
    write_named_list(out, &rows, format)?;
    Ok(())
}

fn color_value<'a>(edit: &'a ThemeEdit, key: &str) -> Result<&'a str> {
    Ok(edit
        .colors
        .iter()
        .find(|color| color.key == key)
        .ok_or_else(|| format!("unknown preset color field: {key}"))?
        .value
        .as_deref()
        .unwrap_or("(inherited)"))
}

fn write_theme_colors(
    out: &mut impl Write,
    edit: &ThemeEdit,
    format: ListFormat,
) -> io::Result<()> {
    let mut rows = vec![(
        "color_format".into(),
        format!("{:?}", edit.format).to_ascii_uppercase(),
    )];
    rows.extend(edit.colors.iter().map(|color| {
        (
            color.key.clone(),
            color.value.clone().unwrap_or_else(|| "(inherited)".into()),
        )
    }));
    write_named_list(out, &rows, format)
}

fn style_value<'a>(values: &'a BTreeMap<String, Option<String>>, key: &str) -> Result<&'a str> {
    Ok(values
        .get(key)
        .ok_or_else(|| format!("unknown global style field: {key}"))?
        .as_deref()
        .unwrap_or("(inherited)"))
}

fn write_style_values(
    out: &mut impl Write,
    values: &BTreeMap<String, Option<String>>,
    format: ListFormat,
) -> io::Result<()> {
    let rows = values
        .iter()
        .map(|(key, value)| {
            let value = value.as_deref().unwrap_or("(inherited)");
            let value = if matches!(format, ListFormat::Tsv) {
                escape_tsv_value(value)
            } else {
                value.to_owned()
            };
            (key.clone(), value)
        })
        .collect::<Vec<_>>();
    write_named_list(out, &rows, format)
}

fn style_patch(key: String, value: String) -> Result<BTreeMap<String, String>> {
    let field = style_fields()
        .find(|field| field.key == key)
        .ok_or_else(|| format!("unknown global style field: {key}"))?;
    if !field.valid(&value) {
        return Err(format!("invalid value for {key}").into());
    }
    Ok(BTreeMap::from([(key, value)]))
}

fn run_operation(
    action: Action,
    config: Config,
    out: &mut impl Write,
    format: ListFormat,
) -> Result<()> {
    match action {
        Action::Deploy => config.deploy()?,
        Action::Sync => config.sync()?,
        Action::Dict { command } => match command {
            Dictionary::List => {
                for name in config.dictionaries()? {
                    writeln!(out, "{name}")?;
                }
            }
            Dictionary::Backup { name } => writeln!(out, "{}", config.backup(&name)?.display())?,
            Dictionary::Restore { file } => config.restore(Path::new(&file))?,
            Dictionary::Export { name, file } => {
                writeln!(out, "{}", config.export(&name, Path::new(&file))?)?
            }
            Dictionary::Import { name, file } => {
                writeln!(out, "{}", config.import(&name, Path::new(&file))?)?
            }
        },
        Action::Schema { command } => match command {
            Schemes::List => {
                let rows = config
                    .schemes()?
                    .available
                    .into_iter()
                    .map(|schema| (schema.id, schema.name))
                    .collect::<Vec<_>>();
                write_named_list(out, &rows, format)?;
            }
            Schemes::Selected => {
                for id in config.schemes()?.enabled {
                    writeln!(out, "{id}")?;
                }
            }
            Schemes::Show { id } => {
                write_scheme_details(out, &config.switcher_details()?, &id, format)?;
            }
            Schemes::Hotkeys => {
                let details = config.switcher_details()?;
                writeln!(
                    out,
                    "{}",
                    details.hotkeys.as_deref().unwrap_or("(not configured)")
                )?;
            }
            Schemes::Set { ids } => config.set_schemes(&ids)?,
        },
        Action::Theme { command } => match command {
            Theme::List => write_named_list(out, &config.themes()?.available, format)?,
            Theme::Show => {
                let themes = config.themes()?;
                writeln!(
                    out,
                    "light\t{}",
                    themes.light.as_deref().unwrap_or("(unset)")
                )?;
                writeln!(
                    out,
                    "dark\t{}",
                    themes.dark.as_deref().unwrap_or("(inherits light)")
                )?;
            }
            Theme::Set { mode, id } => config.set_theme(
                match mode {
                    ThemeMode::Light => ThemeSlot::Light,
                    ThemeMode::Dark => ThemeSlot::Dark,
                },
                &id,
            )?,
            Theme::Color { command } => match command {
                ThemeColor::List { id } => {
                    write_theme_colors(out, &config.edit_theme(&id)?, format)?
                }
                ThemeColor::Get { id, key } => {
                    let edit = config.edit_theme(&id)?;
                    writeln!(out, "{}", color_value(&edit, &key)?)?;
                }
                ThemeColor::Set { id, key, value } => {
                    let edit = config.edit_theme(&id)?;
                    let draft = BTreeMap::from([(key, value)]);
                    // Same validation/version checks and maintenance transaction
                    // as the GUI. Nothing is opened for rendering.
                    config.apply_theme_colors(&edit, &draft)?;
                }
            },
        },
        Action::Style { command } => match command {
            Style::List => write_style_values(out, &config.edit_global_style()?.values, format)?,
            Style::Get { key } => {
                let edit = config.edit_global_style()?;
                writeln!(out, "{}", style_value(&edit.values, &key)?)?;
            }
            Style::Set { key, value } => {
                // Validate before reading the profile or acquiring its locks.
                let draft = style_patch(key, value)?;
                let edit = config.edit_global_style()?;
                config.apply_global_style(&edit, &draft)?;
            }
        },
        Action::Folder { command } => match command {
            FolderCommand::Path { folder } => {
                writeln!(out, "{}", Folder::from(folder).path()?.display())?;
            }
            FolderCommand::Open { folder } => config.open_folder(folder.into())?,
        },
        Action::UserDir { command } => match command {
            UserDirectory::Get => writeln!(out, "{}", preferences::user_dir()?.display())?,
            UserDirectory::Set { path } => preferences::set_user_dir(&path)?,
            UserDirectory::Reset => preferences::reset_user_dir()?,
        },
        Action::Language { command } => match command {
            DisplayLanguage::Get => writeln!(
                out,
                "{}",
                preferences::display_language()?.map_or("system", UiLanguage::locale_tag)
            )?,
            DisplayLanguage::Effective => writeln!(
                out,
                "{}",
                preferences::effective_display_language().locale_tag()
            )?,
            DisplayLanguage::Set { language } => {
                preferences::set_display_language(language.into())?
            }
            DisplayLanguage::Reset => preferences::set_display_language(None)?,
        },
        Action::Update { command } => match command {
            UpdateCommand::Status => writeln!(
                out,
                "{}",
                if preferences::automatic_update_checks()? {
                    "enabled"
                } else {
                    "disabled"
                }
            )?,
            UpdateCommand::Enable => preferences::set_automatic_update_checks(true)?,
            UpdateCommand::Disable => preferences::set_automatic_update_checks(false)?,
            UpdateCommand::Channel { command } => match command {
                UpdateChannelCommand::Get => {
                    writeln!(out, "{}", preferences::update_channel()?.name())?
                }
                UpdateChannelCommand::Set { channel } => {
                    preferences::set_update_channel(channel.into())?
                }
            },
        },
        Action::InputToggle { command } => match command {
            InputToggleCommand::Get => {
                writeln!(out, "{}", preferences::input_toggle_mode()?.name())?
            }
            InputToggleCommand::Set { mode } => preferences::set_input_toggle_mode(mode.into())?,
        },
        Action::Profile { command } => {
            let operation = match command {
                ProfileCommand::Install { .. } | ProfileCommand::Uninstall { .. } => {
                    unreachable!("installer commands preserve exit codes in execute")
                }
                ProfileCommand::List => ProfileOperation::List,
                ProfileCommand::Enable { language } => {
                    ProfileOperation::Enable(language.map(Into::into))
                }
                ProfileCommand::Disable { remove_language } => {
                    ProfileOperation::Disable { remove_language }
                }
                ProfileCommand::Migrate { dry_run } => ProfileOperation::Migrate { dry_run },
            };
            out.write_all(language_profile::execute(operation)?.as_bytes())?;
        }
        Action::Setup { .. } => unreachable!("system setup is dispatched separately"),
        Action::Maintenance { .. } => unreachable!("manual maintenance is dispatched separately"),
    }
    Ok(())
}

const MANUAL_STOP: &str = r"Local\WeaselDeployerManualMaintenanceStop";
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

struct ManualStop(OwnedHandle);

impl ManualStop {
    fn create(name: &str) -> io::Result<Self> {
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: the name is NUL-terminated. Use default security and a
        // non-inheritable handle so the stop event stays local to the owner.
        let raw = unsafe { CreateEventW(null(), 1, 0, name.as_ptr()) };
        // SAFETY: inspect the status before any call can overwrite it.
        let error = unsafe { GetLastError() };
        if raw.is_null() {
            return Err(io::Error::from_raw_os_error(error as i32));
        }
        // SAFETY: CreateEventW returned an owned handle.
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        if error == ERROR_ALREADY_EXISTS {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "a foreground maintenance session is already registered",
            ));
        }
        Ok(Self(handle))
    }

    fn signal(name: &str) -> io::Result<bool> {
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: the name is NUL-terminated for the duration of OpenEventW.
        let raw = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) };
        if raw.is_null() {
            let error = io::Error::last_os_error();
            return if error.kind() == io::ErrorKind::NotFound {
                Ok(false)
            } else {
                Err(error)
            };
        }
        // SAFETY: OpenEventW returned an owned handle with permission to signal.
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        // SAFETY: the owned event stays live through SetEvent.
        if unsafe { SetEvent(handle.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(true)
    }

    fn wait(&self, interrupted: &AtomicBool) -> io::Result<()> {
        while !interrupted.load(Ordering::Relaxed) {
            // SAFETY: self owns the live event. The short wait lets the main
            // thread notice Ctrl+C without sharing handles with the callback.
            match unsafe { WaitForSingleObject(self.0.as_raw_handle(), 100) } {
                WAIT_OBJECT_0 => break,
                WAIT_TIMEOUT => continue,
                _ => return Err(io::Error::last_os_error()),
            }
        }
        Ok(())
    }
}

fn hold_maintenance(mut maintenance: Maintenance) -> Result<()> {
    let _interrupt = ConsoleInterruptGuard::register()?;
    let stop = ManualStop::create(MANUAL_STOP)?;
    maintenance.enter(true)?;
    println!(
        "Maintenance active. Keep this terminal open. Press Ctrl+C or use 'maintenance leave' in another terminal."
    );
    stop.wait(&INTERRUPTED)?;
    // Release the mutex before the existing server initializes Rime.
    maintenance.finish()?;
    println!("Sent the resume request to Weasel.");
    Ok(())
}

// Let a child still receive Ctrl+C / Ctrl+Break. The parent stays alive
// until it can release the mutex and ask Weasel to resume.
unsafe extern "system" fn defer_console_interrupt(event: u32) -> i32 {
    if matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
        INTERRUPTED.store(true, Ordering::Relaxed);
        1
    } else {
        0
    }
}

struct ConsoleInterruptGuard;

impl ConsoleInterruptGuard {
    fn register() -> io::Result<Self> {
        INTERRUPTED.store(false, Ordering::Relaxed);
        // SAFETY: the static callback only updates an atomic flag.
        if unsafe { SetConsoleCtrlHandler(Some(defer_console_interrupt), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self)
    }
}

impl Drop for ConsoleInterruptGuard {
    fn drop(&mut self) {
        // SAFETY: remove the same static callback registered by this guard.
        unsafe { SetConsoleCtrlHandler(Some(defer_console_interrupt), 0) };
    }
}

fn run_program(mut maintenance: Maintenance, program: &[OsString]) -> Result<i32> {
    let (file, args) = program.split_first().ok_or("missing program")?;
    let _interrupt = ConsoleInterruptGuard::register()?;
    maintenance.enter(true)?;
    // No shell is inserted. The caller passes an executable and its argv.
    let child = Command::new(file).args(args).status();
    let resumed = maintenance.finish();
    if let Err(ref error) = resumed {
        eprintln!("weasel-config: could not send the resume request: {error}");
    }
    let code = child?.code().unwrap_or(1);
    Ok(if code == 0 && resumed.is_err() {
        1
    } else {
        code
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_lists_align_display_width_without_changing_tsv() {
        let rows = [
            ("ink".into(), "墨池".into()),
            ("小狼".into(), "Example".into()),
            ("win11_dark".into(), "Win11 暗色".into()),
        ];
        let mut columns = Vec::new();
        write_named_list(&mut columns, &rows, ListFormat::Columns).unwrap();
        assert_eq!(
            String::from_utf8(columns).unwrap(),
            "ink         墨池\n小狼        Example\nwin11_dark  Win11 暗色\n"
        );
        let mut tsv = Vec::new();
        write_named_list(&mut tsv, &rows, ListFormat::Tsv).unwrap();
        assert_eq!(
            String::from_utf8(tsv).unwrap(),
            "ink\t墨池\n小狼\tExample\nwin11_dark\tWin11 暗色\n"
        );
    }

    #[test]
    fn system_setup_dispatches_only_fixed_native_operations() {
        for (name, langid) in [
            ("hans", 0x0804),
            ("hant", 0x0404),
            ("hongkong", 0x0c04),
            ("macau", 0x1404),
            ("singapore", 0x1004),
        ] {
            let cli =
                Cli::try_parse_from(["weasel-config", "setup", "install", "--language", name])
                    .unwrap();
            let Action::Setup {
                command,
                elevated: false,
            } = cli.command
            else {
                panic!("expected normal setup");
            };
            assert_eq!(
                command.elevated_arguments(),
                format!("setup --elevated install --language {name}")
            );
            assert!(
                matches!(command, SetupCommand::Install { language } if language.langid() == langid)
            );
            assert_eq!(ProfileLanguage::from_langid(langid).native_name(), name);
        }
        let cli =
            Cli::try_parse_from(["weasel-config", "setup", "--elevated", "uninstall"]).unwrap();
        assert!(matches!(
            cli.command,
            Action::Setup {
                command: SetupCommand::Uninstall,
                elevated: true
            }
        ));
        assert!(Cli::try_parse_from(["weasel-config", "setup", "install"]).is_err());
        assert!(
            Cli::try_parse_from(["weasel-config", "setup", "install", "--language", "unknown"])
                .is_err()
        );
    }

    #[test]
    fn automatic_updates_cli_has_explicit_status_enable_and_disable_commands() {
        for verb in ["status", "enable", "disable"] {
            let cli = Cli::try_parse_from(["weasel-config", "update", verb]).unwrap();
            assert!(matches!(
                (verb, cli.command),
                (
                    "status",
                    Action::Update {
                        command: UpdateCommand::Status
                    }
                ) | (
                    "enable",
                    Action::Update {
                        command: UpdateCommand::Enable
                    }
                ) | (
                    "disable",
                    Action::Update {
                        command: UpdateCommand::Disable
                    }
                )
            ));
        }
        assert!(Cli::try_parse_from(["weasel-config", "update", "toggle"]).is_err());
    }

    #[test]
    fn update_channel_cli_accepts_only_the_two_upstream_feeds() {
        let cli = Cli::try_parse_from(["weasel-config", "update", "channel", "get"]).unwrap();
        assert!(matches!(
            cli.command,
            Action::Update {
                command: UpdateCommand::Channel {
                    command: UpdateChannelCommand::Get
                }
            }
        ));
        for (name, expected) in [
            ("release", preferences::UpdateChannel::Release),
            ("testing", preferences::UpdateChannel::Testing),
        ] {
            let cli =
                Cli::try_parse_from(["weasel-config", "update", "channel", "set", name]).unwrap();
            assert!(
                matches!(cli.command, Action::Update { command: UpdateCommand::Channel { command: UpdateChannelCommand::Set { channel } } }
                if preferences::UpdateChannel::from(channel) == expected)
            );
        }
        assert!(
            Cli::try_parse_from(["weasel-config", "update", "channel", "set", "beta"]).is_err()
        );
    }

    #[test]
    fn input_toggle_cli_accepts_only_the_two_upstream_modes() {
        let parsed = Cli::try_parse_from(["weasel-config", "input-toggle", "get"]).unwrap();
        assert!(matches!(
            parsed.command,
            Action::InputToggle {
                command: InputToggleCommand::Get
            }
        ));
        for (name, expected) in [
            ("ascii", preferences::InputToggleMode::Ascii),
            ("ime", preferences::InputToggleMode::Ime),
        ] {
            let parsed =
                Cli::try_parse_from(["weasel-config", "input-toggle", "set", name]).unwrap();
            assert!(
                matches!(parsed.command, Action::InputToggle { command: InputToggleCommand::Set { mode } }
                if preferences::InputToggleMode::from(mode) == expected)
            );
        }
        assert!(Cli::try_parse_from(["weasel-config", "input-toggle", "set", "auto"]).is_err());
    }

    #[test]
    fn user_preference_commands_parse_without_accessing_the_registry() {
        let args =
            Cli::try_parse_from(["weasel-config", "user-dir", "set", r"C:\Rime data"]).unwrap();
        assert!(
            matches!(args.command, Action::UserDir { command: UserDirectory::Set { path } }
            if path == Path::new(r"C:\Rime data"))
        );
        for (tag, expected) in [
            ("system", None),
            ("en-US", Some(UiLanguage::English)),
            ("zh-Hans", Some(UiLanguage::SimplifiedChinese)),
            ("zh-Hant", Some(UiLanguage::TraditionalChinese)),
            ("ja-JP", Some(UiLanguage::Japanese)),
            ("ko-KR", Some(UiLanguage::Korean)),
        ] {
            let args = Cli::try_parse_from(["weasel-config", "language", "set", tag]).unwrap();
            assert!(matches!(args.command, Action::Language {
                command: DisplayLanguage::Set { language }
            } if Option::<UiLanguage>::from(language) == expected));
        }
        assert!(Cli::try_parse_from(["weasel-config", "language", "set", "fr-FR"]).is_err());
    }

    #[test]
    fn scheme_info_and_hotkey_commands_parse() {
        let cli = Cli::try_parse_from(["weasel-config", "schema", "show", "luna_pinyin"]).unwrap();
        assert!(
            matches!(cli.command, Action::Schema { command: Schemes::Show { id } } if id == "luna_pinyin")
        );
        let cli = Cli::try_parse_from(["weasel-config", "schema", "hotkeys"]).unwrap();
        assert!(matches!(
            cli.command,
            Action::Schema {
                command: Schemes::Hotkeys
            }
        ));
    }

    #[test]
    fn scheme_detail_rows_preserve_multiline_metadata_in_tsv() {
        let details = SwitcherDetails {
            available: vec![rime_api::SchemaDetails {
                schema: weasel_config::Schema {
                    id: "test".into(),
                    name: "Test".into(),
                },
                author: Some("Author A\nAuthor B".into()),
                description: Some("Line 1\nLine 2\tTabbed".into()),
            }],
            enabled: vec!["test".into()],
            hotkeys: Some("F4".into()),
        };
        let mut output = Vec::new();
        write_scheme_details(&mut output, &details, "test", ListFormat::Tsv).unwrap();
        let output = String::from_utf8(output).unwrap();
        assert!(output.contains("enabled\ttrue\n"));
        assert!(output.contains("author\tAuthor A\\nAuthor B\n"));
        assert!(output.contains("description\tLine 1\\nLine 2\\tTabbed\n"));
        assert!(
            write_scheme_details(&mut Vec::new(), &details, "missing", ListFormat::Tsv).is_err()
        );
    }

    #[test]
    fn preset_color_commands_keep_single_field_semantics() {
        let cli = Cli::try_parse_from([
            "weasel-config",
            "theme",
            "color",
            "set",
            "paper",
            "back_color",
            "system.accent",
        ])
        .unwrap();
        assert!(
            matches!(cli.command, Action::Theme { command: Theme::Color { command: ThemeColor::Set { id, key, value } } } if id == "paper" && key == "back_color" && value == "system.accent")
        );
        assert!(
            Cli::try_parse_from([
                "weasel-config",
                "theme",
                "color",
                "set",
                "paper",
                "style/font_point",
                "12"
            ])
            .is_err()
        );
        assert!(
            Cli::try_parse_from([
                "weasel-config",
                "theme",
                "color",
                "set",
                "paper",
                "back_color",
                "0x123456",
                "text_color",
                "0xABCDEF"
            ])
            .is_err()
        );
        let cli = Cli::try_parse_from([
            "weasel-config",
            "theme",
            "color",
            "get",
            "paper",
            "back_color",
        ])
        .unwrap();
        assert!(matches!(
            cli.command,
            Action::Theme {
                command: Theme::Color {
                    command: ThemeColor::Get { .. }
                }
            }
        ));
        let cli =
            Cli::try_parse_from(["weasel-config", "theme", "color", "list", "paper"]).unwrap();
        assert!(matches!(
            cli.command,
            Action::Theme {
                command: Theme::Color {
                    command: ThemeColor::List { .. }
                }
            }
        ));
    }

    #[test]
    fn color_list_distinguishes_inherited_and_dynamic_values() {
        let edit = ThemeEdit {
            id: "paper".into(),
            name: "Paper".into(),
            format: weasel_core::ColorFormat::Rgba,
            colors: vec![
                weasel_config::ThemeColorValue {
                    key: "back_color".into(),
                    value: Some("system.background".into()),
                },
                weasel_config::ThemeColorValue {
                    key: "text_color".into(),
                    value: None,
                },
            ],
            preview_yaml: String::new(),
        };
        assert_eq!(
            color_value(&edit, "back_color").unwrap(),
            "system.background"
        );
        assert_eq!(color_value(&edit, "text_color").unwrap(), "(inherited)");
        assert!(color_value(&edit, "missing").is_err());
        let mut output = Vec::new();
        write_theme_colors(&mut output, &edit, ListFormat::Tsv).unwrap();
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "color_format\tRGBA\nback_color\tsystem.background\ntext_color\t(inherited)\n"
        );
    }

    #[test]
    fn style_commands_accept_only_one_supported_field() {
        let cli =
            Cli::try_parse_from(["weasel-config", "style", "set", "style/layout/border", "-1"])
                .unwrap();
        assert!(matches!(cli.command,
            Action::Style { command: Style::Set { key, value } }
                if key == "style/layout/border" && value == "-1"));
        assert!(
            Cli::try_parse_from(["weasel-config", "style", "get", "style/color_scheme"]).is_err()
        );
        assert!(
            Cli::try_parse_from([
                "weasel-config",
                "style",
                "set",
                "style/font_point",
                "12",
                "style/mark_text",
                "x"
            ])
            .is_err()
        );
        assert!(Cli::try_parse_from(["weasel-config", "style", "list"]).is_ok());
        assert!(Cli::try_parse_from(["weasel-config", "style", "get", "style/font_point"]).is_ok());
        assert!(style_patch("style/inline_preedit".into(), "true".into()).is_ok());
        assert!(style_patch("style/inline_preedit".into(), "yes".into()).is_err());
        assert!(style_patch("style/font_point".into(), "257".into()).is_err());
        assert!(style_patch("style/label_format".into(), "%n".into()).is_err());
        assert!(style_patch("style/color_scheme".into(), "paper".into()).is_err());
    }

    #[test]
    fn style_output_is_sorted_and_preserves_values() {
        let values = BTreeMap::from([
            ("style/mark_text".into(), Some("a\tb\nc\\d".into())),
            ("style/font_point".into(), None),
            ("style/font_face".into(), Some("Microsoft YaHei".into())),
        ]);
        assert_eq!(
            style_value(&values, "style/font_point").unwrap(),
            "(inherited)"
        );
        assert_eq!(
            style_value(&values, "style/font_face").unwrap(),
            "Microsoft YaHei"
        );
        assert!(style_value(&values, "missing").is_err());
        let mut output = Vec::new();
        write_style_values(&mut output, &values, ListFormat::Tsv).unwrap();
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "style/font_face\tMicrosoft YaHei\nstyle/font_point\t(inherited)\nstyle/mark_text\ta\\tb\\nc\\\\d\n"
        );
    }

    #[test]
    fn folder_commands_use_the_three_shared_folder_kinds() {
        for (name, expected) in [
            ("user", Folder::User),
            ("program", Folder::Program),
            ("log", Folder::Log),
        ] {
            for action in ["path", "open"] {
                let cli = Cli::try_parse_from(["weasel-config", "folder", action, name]).unwrap();
                match cli.command {
                    Action::Folder {
                        command: FolderCommand::Path { folder },
                    } if action == "path" => assert_eq!(Folder::from(folder), expected),
                    Action::Folder {
                        command: FolderCommand::Open { folder },
                    } if action == "open" => assert_eq!(Folder::from(folder), expected),
                    _ => panic!("unexpected folder command"),
                }
            }
        }
        assert!(Cli::try_parse_from(["weasel-config", "folder", "path", "other"]).is_err());
        assert!(Cli::try_parse_from(["weasel-config", "folder", "open", "user", "log"]).is_err());
        let mut output = Vec::new();
        let action = Cli::try_parse_from(["weasel-config", "folder", "path", "program"])
            .unwrap()
            .command;
        run_operation(action, Config, &mut output, ListFormat::Tsv).unwrap();
        assert_eq!(
            String::from_utf8(output).unwrap(),
            format!("{}\n", Folder::Program.path().unwrap().display())
        );
    }

    #[test]
    fn maintenance_run_keeps_child_arguments() {
        let cli = Cli::try_parse_from([
            "weasel-config",
            "maintenance",
            "run",
            "--",
            "test.exe",
            "--help",
            "with spaces",
        ])
        .unwrap();
        let Action::Maintenance {
            command: MaintenanceAction::Run { program },
        } = cli.command
        else {
            panic!("expected maintenance run");
        };
        assert_eq!(program, ["test.exe", "--help", "with spaces"]);
    }
    #[test]
    fn leave_signals_only_the_foreground_event() {
        let name = format!(r"Local\WeaselManualStopFixture-{}", std::process::id());
        assert!(!ManualStop::signal(&name).unwrap());
        let event = ManualStop::create(&name).unwrap();
        assert!(ManualStop::create(&name).is_err());
        assert!(ManualStop::signal(&name).unwrap());
        event.wait(&AtomicBool::new(false)).unwrap();
        drop(event);
        assert!(!ManualStop::signal(&name).unwrap());
    }
}
