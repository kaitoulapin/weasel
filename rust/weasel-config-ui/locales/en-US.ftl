# Weasel Settings UI. Configured schema names, theme names and file paths are data.
window-title = Weasel Settings
window-open-failed = Could not open Weasel Settings: { $error }
page-maintenance = Maintenance
page-schemes = Input Schemes
page-themes = Appearance
page-dictionaries = User Dictionaries
section-maintenance = Maintenance actions
section-schemes = Installed input schemes
section-themes = Candidate window themes
section-dictionaries = Dictionary list
detail-maintenance = Redeploy Weasel's configuration or sync Rime user data.
detail-schemes = Enable the schemes you want, use ↑ and ↓ to reorder them, then apply your changes.
detail-themes = Choose separate candidate window themes for light and dark mode.
detail-dictionaries = Dictionary operations briefly put Weasel in maintenance mode. The input method is unavailable during this time.
current-light-theme = Current light theme
current-dark-theme = Current dark theme
select-light-theme = Set { $name } as the light theme
select-dark-theme = Set { $name } as the dark theme
theme-follow-light = Same as the light theme
theme-not-set = Not set
theme-pending = { $current } → { $pending } (not applied)
theme-not-loaded = Themes haven't been loaded.
theme-empty = No themes found.
themes-applied = Themes applied.
deploy = Redeploy
deploy-description = Rebuild the input schemes and Weasel configuration.
deploy-done = Deployment complete.
sync = Sync user data
sync-description = Create and merge Rime sync snapshots.
sync-done = Sync complete.
schemes-not-loaded = Input schemes haven't been loaded.
scheme-missing = Enabled, but not found in the installed list
schemes-empty = No installed input schemes found.
enabled = Enabled
enable = Enable
schemes-count = { $count ->
        [one] { $count } scheme enabled
       *[other] { $count } schemes enabled
    }
schemes-apply-hint = Applying will redeploy the input schemes.
apply-schemes = Apply schemes
schemes-applied = Input schemes applied.
move-up = Move up
move-down = Move down
dictionary-merge-picker = Choose a dictionary snapshot to merge
dictionary-import-picker = Choose a text table to import into { $name }
dictionary-export-picker = Export text table
file-snapshot = Dictionary snapshot (*.userdb.txt)
file-legacy-snapshot = Legacy dictionary snapshot (*.userdb.kct.snapshot)
file-text = Text files (*.txt)
file-all = All files (*.*)
dictionary-imported = { $count ->
        [one] Imported { $count } entry into { $name }.
       *[other] Imported { $count } entries into { $name }.
    }
dictionary-exported = { $count ->
        [one] Exported { $count } entry: { $path }
       *[other] Exported { $count } entries: { $path }
    }
dictionary-merged = Dictionary snapshot merged.
dictionary-merged-refresh-failed = The snapshot was merged, but the dictionary list couldn't be refreshed: { $error }
dictionary-loading = Loading dictionaries…
dictionary-not-loaded = The dictionary list hasn't been loaded. Select Refresh to retry.
dictionary-empty = No dictionaries in this user directory.
dictionary-rime = Rime user dictionary
dictionary-backup = Back up
dictionary-backed-up = Backup created: { $path }
dictionary-export = Export text
dictionary-import = Import text
dictionary-merge = Merge snapshot
apply = Apply
revert-changes = Revert changes
refresh = Refresh
working = Working…
operation-busy = Another Weasel configuration or maintenance operation is in progress. Try again shortly.
operation-error = Operation failed: { $error }
reveal-output = Show in File Explorer

scheme-hotkeys = Scheme switcher shortcuts
scheme-no-hotkeys = Not configured
scheme-show-details = Show scheme details
scheme-hide-details = Hide scheme details
scheme-author = Author
scheme-description = Description
scheme-no-metadata = Not provided
