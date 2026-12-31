use super::update_feedback::UpdateFeedback;
use std::io;
#[cfg(feature = "desktop-host")]
use std::path::Path;
use tray_icon::menu::{ContextMenu, Menu, MenuItem, PredefinedMenuItem};
#[cfg(feature = "desktop-host")]
use weasel_core::resolve_ui_language;
use weasel_core::{NativeMessage, UiLanguage, native_text};
use weasel_platform::tray::default_menu_item;
#[cfg(feature = "desktop-host")]
use weasel_platform::{registry::CurrentUserKey, system::user_ui_language};

pub(super) const ENABLE_ASCII: u32 = 40013;
pub(super) const DISABLE_ASCII: u32 = 40014;

/// Stable IDs are shared with the TSF client and existing IPC commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub(super) enum Command {
    Exit = 40001,
    Deploy = 40002,
    CheckUpdate = 40003,
    Forum = 40004,
    Homepage = 40005,
    ProgramFolder = 40006,
    UserFolder = 40007,
    Settings = 40008,
    Help = 40009,
    DictionaryManager = 40010,
    Sync = 40012,
    LogFolder = 40016,
    InputSchemes = 40017,
    Appearance = 40018,
    ShowMenu = 40019,
    OpenReleases = 40020,
}

impl Command {
    pub(super) const ALL: &[Self] = &[
        Self::Exit,
        Self::Deploy,
        Self::CheckUpdate,
        Self::Forum,
        Self::Homepage,
        Self::ProgramFolder,
        Self::UserFolder,
        Self::Settings,
        Self::Help,
        Self::DictionaryManager,
        Self::Sync,
        Self::LogFolder,
        Self::InputSchemes,
        Self::Appearance,
        Self::ShowMenu,
        Self::OpenReleases,
    ];

    pub(super) fn from_id(id: u16) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|command| *command as u16 == id)
    }

    pub(super) fn from_menu_id(id: &str) -> Option<Self> {
        let value = id.parse::<u16>().ok()?;
        if value == Self::OpenReleases as u16 {
            return Some(Self::OpenReleases);
        }
        MENU.iter()
            .flatten()
            .find_map(|&(command, _)| (command as u16 == value).then_some(command))
    }
}

// None represents a separator. The original list and mnemonics are unchanged.
const MENU: &[Option<(Command, NativeMessage)>] = &[
    Some((Command::Settings, NativeMessage::Settings)),
    Some((Command::InputSchemes, NativeMessage::InputSchemes)),
    Some((Command::Appearance, NativeMessage::Appearance)),
    Some((Command::DictionaryManager, NativeMessage::DictionaryManager)),
    Some((Command::Sync, NativeMessage::Sync)),
    None,
    Some((Command::UserFolder, NativeMessage::UserFolder)),
    Some((Command::ProgramFolder, NativeMessage::ProgramFolder)),
    Some((Command::LogFolder, NativeMessage::LogFolder)),
    None,
    Some((Command::Help, NativeMessage::Help)),
    Some((Command::Forum, NativeMessage::Forum)),
    None,
    Some((Command::CheckUpdate, NativeMessage::CheckUpdate)),
    Some((Command::Deploy, NativeMessage::Deploy)),
    Some((Command::Exit, NativeMessage::Exit)),
];

#[cfg(feature = "desktop-host")]
pub(super) fn language() -> UiLanguage {
    let preference = CurrentUserKey::new(r"Software\Rime\Weasel")
        .and_then(|key| key.read("Language"))
        .ok()
        .flatten();
    resolve_ui_language(preference.as_deref(), user_ui_language())
}

#[cfg(feature = "desktop-host")]
pub(super) fn ime_name() -> &'static str {
    match user_ui_language() {
        0x0404 | 0x0804 | 0x0c04 | 0x1004 | 0x1404 => "小狼毫",
        _ => "Weasel",
    }
}

pub(super) fn text(language: UiLanguage, key: NativeMessage) -> String {
    String::from_utf16_lossy(native_text(language, key))
}

fn entries(config_available: bool) -> impl Iterator<Item = Option<(Command, NativeMessage)>> {
    MENU.iter().copied().filter(move |entry| {
        config_available
            || !matches!(
                entry,
                Some((
                    Command::Settings
                        | Command::InputSchemes
                        | Command::Appearance
                        | Command::DictionaryManager,
                    _
                ))
            )
    })
}

#[cfg(feature = "desktop-host")]
pub(super) fn build(install_dir: &Path, update: UpdateFeedback) -> io::Result<Menu> {
    build_for(
        language(),
        install_dir.join("weasel-config-ui.exe").is_file(),
        update,
    )
}

fn build_for(
    language: UiLanguage,
    config_available: bool,
    update: UpdateFeedback,
) -> io::Result<Menu> {
    let menu = Menu::new();
    for entry in entries(config_available) {
        let result = match entry {
            Some((Command::CheckUpdate, key)) => {
                menu.append(&MenuItem::with_id(
                    (Command::CheckUpdate as u16).to_string(),
                    text(
                        language,
                        if update.busy() {
                            NativeMessage::UpdateChecking
                        } else {
                            key
                        },
                    ),
                    !update.busy(),
                    None,
                ))
                .map_err(io::Error::other)?;
                if update.show_releases() {
                    menu.append(&MenuItem::with_id(
                        (Command::OpenReleases as u16).to_string(),
                        text(language, NativeMessage::UpdateOpenReleases),
                        true,
                        None,
                    ))
                    .map_err(io::Error::other)?;
                }
                continue;
            }
            Some((command, key)) => menu.append(&MenuItem::with_id(
                (command as u16).to_string(),
                text(language, key),
                true,
                None,
            )),
            None => menu.append(&PredefinedMenuItem::separator()),
        };
        result.map_err(io::Error::other)?;
    }
    if config_available {
        default_menu_item(menu.hpopupmenu());
    }
    Ok(menu)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actual_native_menu_matches_all_five_catalogs() {
        use tray_icon::menu::MenuItemKind;
        for language in [
            UiLanguage::English,
            UiLanguage::SimplifiedChinese,
            UiLanguage::TraditionalChinese,
            UiLanguage::Japanese,
            UiLanguage::Korean,
        ] {
            for available in [true, false] {
                let menu = build_for(language, available, UpdateFeedback::Idle).unwrap();
                let items = menu.items();
                assert_eq!(items.len(), entries(available).count());
                for (item, entry) in items.into_iter().zip(entries(available)) {
                    match (item, entry) {
                        (MenuItemKind::MenuItem(item), Some((command, key))) => {
                            assert_eq!(item.id().as_ref(), (command as u16).to_string());
                            assert_eq!(item.text(), text(language, key));
                        }
                        (MenuItemKind::Predefined(_), None) => {}
                        _ => panic!("menu item order or kind changed"),
                    }
                }
            }
        }
    }

    #[test]
    fn update_menu_disables_check_and_exposes_release_fallback_only_when_needed() {
        use tray_icon::menu::MenuItemKind;
        for (state, expected_enabled, expected_fallback) in [
            (UpdateFeedback::Idle, true, false),
            (
                UpdateFeedback::Checking(std::time::Instant::now()),
                false,
                false,
            ),
            (UpdateFeedback::Slow, false, true),
            (UpdateFeedback::Dismissed, false, true),
            (UpdateFeedback::Failed, true, true),
        ] {
            let menu = build_for(UiLanguage::English, true, state).unwrap();
            let items = menu
                .items()
                .into_iter()
                .filter_map(|item| match item {
                    MenuItemKind::MenuItem(item) => Some(item),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let check = items
                .iter()
                .find(|item| item.id().as_ref() == "40003")
                .unwrap();
            assert_eq!(check.is_enabled(), expected_enabled);
            assert_eq!(
                check.text(),
                text(
                    UiLanguage::English,
                    if expected_enabled {
                        NativeMessage::CheckUpdate
                    } else {
                        NativeMessage::UpdateChecking
                    }
                )
            );
            let fallback = items.iter().find(|item| item.id().as_ref() == "40020");
            assert_eq!(fallback.is_some(), expected_fallback);
            assert_eq!(Command::from_menu_id("40020"), Some(Command::OpenReleases));
        }
    }

    #[test]
    fn legacy_commands_and_missing_settings_are_preserved() {
        let source = include_str!("../../../../resource/resource.h");
        assert!(source.contains(&format!(
            "#define ID_WEASELTRAY_ENABLE_ASCII {ENABLE_ASCII}"
        )));
        assert!(source.contains(&format!(
            "#define ID_WEASELTRAY_DISABLE_ASCII {DISABLE_ASCII}"
        )));
        for (name, command) in [
            ("QUIT", Command::Exit),
            ("DEPLOY", Command::Deploy),
            ("CHECKUPDATE", Command::CheckUpdate),
            ("FORUM", Command::Forum),
            ("HOMEPAGE", Command::Homepage),
            ("INSTALLDIR", Command::ProgramFolder),
            ("USERCONFIG", Command::UserFolder),
            ("SETTINGS", Command::Settings),
            ("WIKI", Command::Help),
            ("DICT_MANAGEMENT", Command::DictionaryManager),
            ("SYNC", Command::Sync),
            ("LOGDIR", Command::LogFolder),
            ("INPUT_SCHEMES", Command::InputSchemes),
            ("APPEARANCE", Command::Appearance),
        ] {
            assert!(
                source
                    .lines()
                    .any(|line| line == format!("#define ID_WEASELTRAY_{name} {}", command as u16))
            );
            assert_eq!(Command::from_id(command as u16), Some(command));
            if command != Command::Homepage {
                assert_eq!(
                    Command::from_menu_id(&(command as u16).to_string()),
                    Some(command)
                );
            }
        }
        assert_eq!(entries(true).flatten().count(), 13);
        assert_eq!(entries(false).flatten().count(), 9);
        assert_eq!(Command::from_menu_id("40019"), None);
        assert_eq!(Command::from_id(40005), Some(Command::Homepage));
        assert_eq!(Command::from_id(40019), Some(Command::ShowMenu));
        assert_eq!(Command::from_id(65535), None);
    }
}
