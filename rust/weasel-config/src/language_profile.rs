//! Windows language-list operations. TSF's InstallLayoutOrTip cannot select
//! the exact BCP-47 language group on current Windows; use the supported
//! International PowerShell module instead. The command is embedded, not an
//! external script, and receives only typed, fixed arguments from Rust.
use std::io;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

const WEASEL_ID: &str =
    "{A3F4CDED-B1E9-41EE-9CA6-7B4D0DE6CB0A}{3D02CAB6-2B8E-4781-BA20-1C9267529467}";

/// Language profile registered by native TSF setup (not a Rime schema).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputProfile {
    Hans,
    Hant,
    Hongkong,
    Macau,
    Singapore,
}

impl InputProfile {
    fn language(self) -> &'static str {
        match self {
            Self::Hans => "zh-Hans-CN",
            Self::Hant => "zh-Hant-TW",
            Self::Hongkong => "zh-Hant-HK",
            Self::Macau => "zh-Hant-MO",
            Self::Singapore => "zh-Hans-SG",
        }
    }

    fn langid(self) -> u16 {
        match self {
            Self::Hans => 0x0804,
            Self::Hant => 0x0404,
            Self::Hongkong => 0x0c04,
            Self::Macau => 0x1404,
            Self::Singapore => 0x1004,
        }
    }

    fn matches_tag(self, tag: &str) -> bool {
        tag.eq_ignore_ascii_case(self.language())
            || tag.eq_ignore_ascii_case(match self {
                Self::Hans => "zh-CN",
                Self::Hant => "zh-TW",
                Self::Hongkong => "zh-HK",
                Self::Macau => "zh-MO",
                Self::Singapore => "zh-SG",
            })
    }

    fn family(self) -> &'static str {
        match self {
            Self::Hans | Self::Singapore => "hans",
            Self::Hant | Self::Hongkong | Self::Macau => "hant",
        }
    }

    fn tip(self) -> String {
        format!("{:04X}:{WEASEL_ID}", self.langid())
    }
}

#[derive(Clone, Copy)]
pub enum ProfileOperation {
    List,
    Enable(Option<InputProfile>),
    Disable { remove_language: bool },
    Migrate { dry_run: bool },
}

#[allow(unsafe_code, reason = "resolve trusted Windows system directory")]
fn system_powershell() -> io::Result<PathBuf> {
    let mut path = [0u16; 260];
    // SAFETY: path is writable for the supplied number of UTF-16 code units.
    let count = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), 260) } as usize;
    if count == 0 {
        return Err(io::Error::last_os_error());
    }
    if count >= path.len() {
        return Err(io::Error::other("Windows system directory is too long"));
    }
    use std::os::windows::ffi::OsStringExt;
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&path[..count]))
        .join(r"WindowsPowerShell\v1.0\powershell.exe"))
}

/// The adapter invokes the documented cmdlets in the current user's session.
/// PowerShell receives only our built-in script and enum-derived arguments.
/// No elevated permissions or execution-policy bypass are requested.
pub fn execute(operation: ProfileOperation) -> io::Result<String> {
    let output = Command::new(system_powershell()?)
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
        .arg(command(operation))
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        return Err(io::Error::other(format!(
            "Windows language profile operation failed ({}): {}",
            output.status,
            error.trim()
        )));
    }
    String::from_utf8(output.stdout)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

// Parse the same read-only listing exposed through the CLI. Avoid letting
// Windows silently merge a missing regional tag into an existing group.
fn profile_rows(list: &str) -> impl Iterator<Item = (&str, &str)> {
    list.lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(tag, _)| *tag != "default override")
}

fn chinese_family(tag: &str) -> Option<&'static str> {
    let tag = tag.to_ascii_lowercase();
    if tag == "zh-hans" || tag.starts_with("zh-hans-") || matches!(tag.as_str(), "zh-cn" | "zh-sg")
    {
        Some("hans")
    } else if tag == "zh-hant"
        || tag.starts_with("zh-hant-")
        || matches!(tag.as_str(), "zh-tw" | "zh-hk" | "zh-mo")
    {
        Some("hant")
    } else {
        None
    }
}

fn validate_install_target(list: &str, profile: InputProfile) -> io::Result<()> {
    if !profile_rows(list).any(|(tag, _)| profile.matches_tag(tag))
        && let Some((tag, _)) =
            profile_rows(list).find(|(tag, _)| chinese_family(tag) == Some(profile.family()))
    {
        return Err(io::Error::other(format!(
            "Windows already has {tag}. Change the preferred language in Windows Settings to {} before installing that profile.",
            profile.language()
        )));
    }
    Ok(())
}

fn contains_target(list: &str, profile: InputProfile) -> bool {
    let tip = profile.tip();
    profile_rows(list)
        .any(|(tag, value)| profile.matches_tag(tag) && value.eq_ignore_ascii_case(&tip))
}

/// Check that Windows can represent the requested installer region without
/// changing the current user's existing preferred language groups.
pub fn validate_setup_profile(profile: InputProfile) -> io::Result<()> {
    validate_install_target(&execute(ProfileOperation::List)?, profile)
}

/// Ensure the selected profile was actually enabled in the intended group.
/// A native registration may succeed without adding an absent language.
pub fn ensure_setup_profile(profile: InputProfile) -> io::Result<()> {
    if !contains_target(&execute(ProfileOperation::List)?, profile) {
        execute(ProfileOperation::Enable(Some(profile)))?;
        if !contains_target(&execute(ProfileOperation::List)?, profile) {
            return Err(io::Error::other(
                "Windows did not enable the requested input profile",
            ));
        }
    }
    Ok(())
}

/// Installer-only operations preserve the previous setup helper's migration,
/// cleanup, and exit-code contract. The source is compiled into the CLI;
/// execution does not depend on a separately installed PowerShell file.
pub fn execute_setup(profile: InputProfile, uninstall: bool) -> io::Result<i32> {
    let command = setup_command(profile, uninstall);
    let output = Command::new(system_powershell()?)
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
        .arg(command)
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    match output.status.code() {
        Some(0) => Ok(0),
        Some(2) if !uninstall => Ok(2),
        _ => Err(io::Error::other(format!(
            "Windows language profile setup failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ))),
    }
}

fn setup_command(profile: InputProfile, uninstall: bool) -> String {
    let source = include_str!("language_profile/setup.ps1");
    let flag = if uninstall { " -Uninstall" } else { "" };
    format!("& {{\n{source}\n}} -Tip '{}'{}", profile.tip(), flag)
}

fn command(operation: ProfileOperation) -> String {
    // No arbitrary user-supplied strings are interpolated into PowerShell.
    let (action, language, tip, option) = match operation {
        ProfileOperation::List => ("list", "", String::new(), false),
        ProfileOperation::Enable(Some(profile)) => {
            ("enable", profile.language(), profile.tip(), true)
        }
        ProfileOperation::Enable(None) => ("enable", "", String::new(), false),
        ProfileOperation::Disable { remove_language } => {
            ("disable", "", String::new(), remove_language)
        }
        ProfileOperation::Migrate { dry_run } => ("migrate", "", String::new(), dry_run),
    };
    let flag = if option { "$true" } else { "$false" };
    format!("& {{\n{SCRIPT}\n}} '{action}' '{language}' '{tip}' {flag} '{WEASEL_ID}'")
}

const SCRIPT: &str = r#"
param([string]$Action, [string]$Language, [string]$Tip, [bool]$Option, [string]$WeaselId)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$WarningPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)

function Get-TipId([string]$Value) {
    return ($Value -split ':', 2)[1]
}

# Windows can merge regional Chinese variants of the same script into the
# already-present preferred language, even through Set-WinUserLanguageList.
# Reject that case before changing the user's language preferences.
function Get-ChineseFamily([string]$Tag) {
    if ($Tag -match '^zh-Hans(?:-|$)' -or $Tag -in @('zh-CN', 'zh-SG')) { return 'Hans' }
    if ($Tag -match '^zh-Hant(?:-|$)' -or $Tag -in @('zh-TW', 'zh-HK', 'zh-MO')) { return 'Hant' }
    return ''
}

function Get-DefaultTip {
    return (Get-WinDefaultInputMethodOverride).InputMethodTip
}

function Get-Snapshot($List) {
    return @($List | ForEach-Object {
        "$($_.LanguageTag)`t$($_.InputMethodTips -join ',')"
    })
}

function Write-ProfileList($List) {
    foreach ($entry in $List) {
        if ($entry.InputMethodTips.Count -eq 0) {
            Write-Output "$($entry.LanguageTag)`t( none )"
        } else {
            foreach ($value in $entry.InputMethodTips) {
                Write-Output "$($entry.LanguageTag)`t$value"
            }
        }
    }
    $default = Get-DefaultTip
    if (-not $default) { $default = '(automatic)' }
    Write-Output "default override`t$default"
}

try {
    $list = Get-WinUserLanguageList
    $initial = @(Get-Snapshot $list)
    $default = Get-DefaultTip
    $expectedDefault = $default
    $changed = $false
    if ($Action -eq 'list') {
        Write-ProfileList $list
        exit 0
    }

    if ($Action -eq 'enable') {
        if (-not $Language) {
            $profile = (Get-ItemProperty -LiteralPath 'HKCU:\Software\Rime\Weasel' -Name Profile).Profile
            $Language, $langid = switch ($profile) {
                'hans' { 'zh-Hans-CN', '0804' }
                'hant' { 'zh-Hant-TW', '0404' }
                'hongkong' { 'zh-Hant-HK', '0C04' }
                'macau' { 'zh-Hant-MO', '1404' }
                'singapore' { 'zh-Hans-SG', '1004' }
                default { throw 'Unknown installed Weasel profile; specify --language.' }
            }
            $Tip = "${langid}:$WeaselId"
        }
        $target = $list | Where-Object LanguageTag -IEQ $Language | Select-Object -First 1
        # If the legacy experiment misplaced this exact TIP, do not silently
        # remove a preferred language or duplicate the input method.
        $misplaced = @($list | Where-Object {
            $_.LanguageTag -ine $Language -and $_.InputMethodTips -icontains $Tip
        })
        if ($misplaced.Count) {
            throw "TIP is already enabled under $($misplaced.LanguageTag -join ', '), not $Language. Disable it first (use --remove-language if it is the last input method)."
        }
        if (-not $target) {
            if (-not $Option) { throw "Windows language $Language is absent; specify --language explicitly to add it." }
            $family = Get-ChineseFamily $Language
            $conflicts = @($list | Where-Object { $family -and (Get-ChineseFamily $_.LanguageTag) -eq $family })
            if ($conflicts.Count) {
                throw "Windows already has $($conflicts.LanguageTag -join ', '). Adding $Language may merge it into that language. Remove or change the existing preferred language in Windows Settings first."
            }
            $target = (New-WinUserLanguageList $Language)[0]
            if ($target.LanguageTag -ine $Language) {
                throw "Windows created $($target.LanguageTag) rather than $Language; no changes made."
            }
            $target.InputMethodTips.Clear()
            $list.Add($target)
            $changed = $true
        }
        if ($target.InputMethodTips -inotcontains $Tip) {
            $target.InputMethodTips.Add($Tip)
            $changed = $true
        }
    } elseif ($Action -eq 'disable') {
        $emptied = @()
        foreach ($entry in $list) {
            $remaining = @($entry.InputMethodTips | Where-Object { (Get-TipId $_) -ine $WeaselId })
            if ($remaining.Count -eq $entry.InputMethodTips.Count) { continue }
            if (-not $remaining.Count) {
                if (-not $Option) { throw "Weasel is the last input method for $($entry.LanguageTag); use --remove-language to explicitly remove that language." }
                $emptied += $entry
                continue
            }
            $entry.InputMethodTips.Clear()
            foreach ($value in $remaining) { $entry.InputMethodTips.Add($value) }
            $changed = $true
        }
        if ($emptied.Count -ge $list.Count) { throw 'Refusing to remove all Windows input languages.' }
        foreach ($entry in $emptied) { [void]$list.Remove($entry); $changed = $true }
        if ($default -and (Get-TipId $default) -ieq $WeaselId) { $expectedDefault = $null }
    } elseif ($Action -eq 'migrate') {
        # Only migrate current-user TIPs. Do not delete shared IMM registrations.
        $legacy = @(Get-ChildItem 'Registry::HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Keyboard Layouts' |
            Where-Object { $_.PSChildName -match '^[0-9a-f]{8}$' -and $_.GetValue('Ime File') -ieq 'weasel.ime' } |
            ForEach-Object PSChildName)
        $substitutesPath = 'Registry::HKEY_CURRENT_USER\Keyboard Layout\Substitutes'
        if ($legacy.Count -and (Test-Path $substitutesPath)) {
            $substitutes = Get-Item $substitutesPath
            $legacy += @($substitutes.GetValueNames() | Where-Object {
                $_ -match '^[0-9a-f]{8}$' -and $legacy -icontains $substitutes.GetValue($_)
            })
        }
        foreach ($entry in $list) {
            $remaining = @()
            foreach ($value in $entry.InputMethodTips) {
                if ($legacy -icontains (Get-TipId $value)) {
                    $replacement = ($value -split ':', 2)[0] + ':' + $WeaselId
                    Write-Output "$value`t$replacement"
                    if ($default -ieq $value) { $expectedDefault = $replacement }
                    $value = $replacement
                }
                if ($remaining -inotcontains $value) { $remaining += $value }
            }
            if (($remaining -join ',') -ine ($entry.InputMethodTips -join ',')) {
                $entry.InputMethodTips.Clear()
                foreach ($value in $remaining) { $entry.InputMethodTips.Add($value) }
                $changed = $true
            }
        }
        if ($Option) { exit 0 }
    } else { throw "Unsupported profile operation: $Action" }

    $expected = @(Get-Snapshot $list)
    if ($changed) {
        # Read again immediately before writing to avoid clobbering changes
        # made by Windows Settings or another application during planning.
        if (((Get-Snapshot (Get-WinUserLanguageList)) -join "`n") -ine ($initial -join "`n")) {
            throw 'Windows input settings changed during planning; retry.'
        }
        Set-WinUserLanguageList -LanguageList $list -Force
    }
    if ($expectedDefault -ine (Get-DefaultTip)) {
        if ($expectedDefault) { Set-WinDefaultInputMethodOverride -InputTip $expectedDefault }
        else { Set-WinDefaultInputMethodOverride }
    }
    $actual = Get-WinUserLanguageList
    if (((Get-Snapshot $actual) -join "`n") -ine ($expected -join "`n") -or (Get-DefaultTip) -ine $expectedDefault) {
        throw 'Windows did not preserve the requested language list, input methods or default override; inspect profile list.'
    }
    if ($Action -eq 'enable') { Write-Output "$Language`t$Tip" }
    exit 0
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_rejects_regional_group_conflicts_before_registration() {
        let list = format!(
            "en-US\t0409:00000409\nzh-Hans-SG\t{}\ndefault override\t(automatic)",
            InputProfile::Singapore.tip()
        );
        assert!(validate_install_target(&list, InputProfile::Singapore).is_ok());
        assert!(validate_install_target(&list, InputProfile::Hans).is_err());
        assert!(validate_install_target(&list, InputProfile::Hant).is_ok());
        assert!(contains_target(&list, InputProfile::Singapore));
        assert!(!contains_target(&list, InputProfile::Hans));
        let misplaced = format!("zh-Hans-CN\t{}", InputProfile::Singapore.tip());
        assert!(!contains_target(&misplaced, InputProfile::Singapore));
    }

    #[test]
    fn maps_all_setup_profiles_to_exact_language_tags() {
        for (profile, tag, id) in [
            (InputProfile::Hans, "zh-Hans-CN", "0804:"),
            (InputProfile::Hant, "zh-Hant-TW", "0404:"),
            (InputProfile::Hongkong, "zh-Hant-HK", "0C04:"),
            (InputProfile::Macau, "zh-Hant-MO", "1404:"),
            (InputProfile::Singapore, "zh-Hans-SG", "1004:"),
        ] {
            assert_eq!(profile.language(), tag);
            assert!(profile.tip().starts_with(id));
            let invocation = command(ProfileOperation::Enable(Some(profile)));
            assert!(invocation.ends_with(&format!(
                "'enable' '{tag}' '{}' $true '{WEASEL_ID}'",
                profile.tip()
            )));
        }
    }

    #[test]
    fn explicit_removal_and_preview_are_separate_modes() {
        assert!(
            command(ProfileOperation::Disable {
                remove_language: false
            })
            .contains("'disable' '' '' $false")
        );
        assert!(
            command(ProfileOperation::Disable {
                remove_language: true
            })
            .contains("'disable' '' '' $true")
        );
        assert!(
            command(ProfileOperation::Migrate { dry_run: true }).contains("'migrate' '' '' $true")
        );
        assert!(command(ProfileOperation::List).contains("'list' '' '' $false"));
    }
    #[test]
    fn conflicting_regional_groups_are_rejected_before_writing() {
        // Shadow every Windows cmdlet the enable branch can call. This
        // regression runs against synthetic data, never the user's profile.
        let mock = r#"
function Get-WinUserLanguageList {
    [pscustomobject]@{LanguageTag='zh-Hans-CN';InputMethodTips=@('0804:00000409')}
}
function Get-WinDefaultInputMethodOverride {}
function New-WinUserLanguageList { throw 'unexpected language creation' }
function Set-WinUserLanguageList { throw 'unexpected language write' }
function Set-WinDefaultInputMethodOverride { throw 'unexpected default write' }
"#;
        let invocation = format!(
            "{mock}\n{}",
            command(ProfileOperation::Enable(Some(InputProfile::Singapore)))
        );
        let output = Command::new(system_powershell().unwrap())
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
            .arg(invocation)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .unwrap();
        assert!(!output.status.success());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains("Windows already has zh-Hans-CN"), "{error}");
        assert!(!error.contains("unexpected language"));
    }
    #[test]
    fn embedded_setup_preserves_missing_language_exit_code() {
        // The process uses only mocks; even a regression cannot modify
        // the real user's language list, default override or legacy layouts.
        let mock = r#"
function Get-ChildItem { return @() }
function Get-WinUserLanguageList { return ,@([pscustomobject]@{LanguageTag='en-US';InputMethodTips=@('0409:00000409')}) }
function Get-WinDefaultInputMethodOverride {}
function Set-WinUserLanguageList { throw 'unexpected write' }
function Set-WinDefaultInputMethodOverride { throw 'unexpected default write' }
function Remove-Item { throw 'unexpected registry removal' }
"#;
        let invocation = format!("{mock}\n{}", setup_command(InputProfile::Singapore, false));
        let result = Command::new(system_powershell().unwrap())
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
            .arg(invocation)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .unwrap();
        assert_eq!(
            result.status.code(),
            Some(2),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
}
