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

theme-edit-title = Edit color scheme
theme-edit-description = Changes affect only this color scheme. If both modes use it, both share the same colors.
theme-edit-cancel = Cancel
theme-color-inherited = Inherited
theme-color-invalid = Enter a valid color value or choose a system color.
theme-system-colors = System colors
theme-pick-desktop = Pick from screen
theme-pick-error = Could not open the screen color picker.

theme-field-back-color = Window background
theme-field-shadow-color = Window shadow
theme-field-prevpage-color = Previous page arrow
theme-field-nextpage-color = Next page arrow
theme-field-text-color = Preedit text
theme-field-candidate-text-color = Candidate text
theme-field-candidate-back-color = Candidate background
theme-field-border-color = Window border
theme-field-hilited-text-color = Highlighted preedit text
theme-field-hilited-back-color = Highlighted preedit background
theme-field-hilited-candidate-text-color = Highlighted candidate text
theme-field-hilited-candidate-back-color = Highlighted candidate background
theme-field-hilited-candidate-shadow-color = Highlighted candidate shadow
theme-field-hilited-shadow-color = Highlighted preedit shadow
theme-field-candidate-shadow-color = Candidate shadow
theme-field-candidate-border-color = Candidate border
theme-field-hilited-candidate-border-color = Highlighted candidate border
theme-field-label-color = Candidate label
theme-field-hilited-label-color = Highlighted candidate label
theme-field-comment-text-color = Candidate comment
theme-field-hilited-comment-text-color = Highlighted candidate comment
theme-field-hilited-mark-color = Highlighted candidate marker
theme-system-accent = Accent
theme-system-accent-light1 = Accent light 1
theme-system-accent-light2 = Accent light 2
theme-system-accent-light3 = Accent light 3
theme-system-accent-dark1 = Accent dark 1
theme-system-accent-dark2 = Accent dark 2
theme-system-accent-dark3 = Accent dark 3
theme-system-foreground = Foreground
theme-system-background = Background
