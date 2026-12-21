use std::ffi::CStr;

/// Command IDs shared with WeaselDeployerRust.h. The native host only
/// executes the selected action; it does not interpret the arguments again.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Configure = 0,
    Help = 1,
    Deploy = 2,
    Install = 3,
    Sync = 4,
    DictionaryDialog = 5,
    DictionaryHelp = 6,
    DictionaryUsageError = 7,
    DictionaryList = 8,
    DictionaryBackup = 9,
    DictionaryRestore = 10,
    DictionaryExport = 11,
    DictionaryImport = 12,
}

pub(crate) fn parse(count: usize, matches: impl Fn(usize, &str) -> bool) -> Action {
    use Action::{
        Configure, Deploy, DictionaryBackup, DictionaryDialog, DictionaryExport, DictionaryHelp,
        DictionaryImport, DictionaryList, DictionaryRestore, DictionaryUsageError, Help, Install,
        Sync,
    };

    if count == 0 {
        return Configure;
    }
    if matches(0, "/dict") {
        return match count {
            1 => DictionaryDialog,
            2 if matches(1, "help") => DictionaryHelp,
            2 if matches(1, "list") => DictionaryList,
            3 if matches(1, "backup") => DictionaryBackup,
            3 if matches(1, "restore") => DictionaryRestore,
            4 if matches(1, "export") => DictionaryExport,
            4 if matches(1, "import") => DictionaryImport,
            _ => DictionaryUsageError,
        };
    }
    if count == 1 {
        if matches(0, "/?") || matches(0, "/help") {
            return Help;
        }
        if matches(0, "/deploy") {
            return Deploy;
        }
        if matches(0, "/install") {
            return Install;
        }
        if matches(0, "/sync") {
            return Sync;
        }
    }
    // The previous entry point opens normal configuration for unknown
    // top-level arguments, including recognized switches with extra values.
    Configure
}

pub(crate) fn help_text(kind: i32) -> &'static CStr {
    match kind {
        0 => {
            c"\n\n/dict list - List user dictionaries\n\
                /dict backup <dict> - Backup a user dictionary\n\
                /dict restore <file> - Restore a user dictionary snapshot\n\
                /dict export <dict> <file> - Export a user dictionary\n\
                /dict import <dict> <file> - Import a user dictionary"
        }
        1 => {
            c"Usage: WeaselDeployer.exe [options]\n\
                /? or /help\t\t- Show this help message\n\
                /deploy\t\t- Update Workspace\n\
                /dict\t\t- Manage dictionary\n\
                /dict list\t\t- List user dictionaries\n\
                /dict backup <dict>\t- Backup a user dictionary\n\
                /dict restore <file>\t- Restore a user dictionary snapshot\n\
                /dict export <dict> <file>\t- Export a user dictionary\n\
                /dict import <dict> <file>\t- Import a user dictionary\n\
                /sync\t\t- Sync user data\n\
                /install\t\t- Install Weasel (Initial deployment)"
        }
        2 => {
            c"Usage: WeaselDeployer.exe /dict <command> [arguments]\n\
                Commands:\n\
                \x20\x20list\n\
                \x20\x20backup <dict-name>\n\
                \x20\x20restore <snapshot-file>\n\
                \x20\x20export <dict-name> <text-file>\n\
                \x20\x20import <dict-name> <text-file>\n"
        }
        _ => c"",
    }
}
