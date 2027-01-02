param(
  [Parameter(Mandatory = $true)]
  [string]$Installer
)

$ErrorActionPreference = 'Stop'
$engineCompiledDefault = switch ($env:WEASEL_LIBRIME_DELIVERY) {
  'nightly' { 'build\default.config.bin' }
  'stable' { 'build\default.yaml' }
  default { throw 'The CI delivery lane must be specified.' }
}
. (Join-Path $PSScriptRoot 'AssertWeaselSignature.ps1')

# This test installs software and changes language settings on a disposable runner.
if ($env:GITHUB_ACTIONS -ne 'true') {
  throw 'Run this test only on a disposable GitHub Actions runner.'
}

$tipWeasel = '0804:{A3F4CDED-B1E9-41EE-9CA6-7B4D0DE6CB0A}{3D02CAB6-2B8E-4781-BA20-1C9267529467}'
$tipPinyin = '0804:{81D4E9C9-1D3B-41BC-9E6C-4B40BF79E35E}{FA550B04-5AD7-411F-A5AC-CA038EC515D7}'
$registryPath = 'HKLM:\SOFTWARE\WOW6432Node\Rime\Weasel'
$machineEnvironment = 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment'
$pathOwnerKey = 'HKLM:\SOFTWARE\Rime\Weasel\Installer'

function Write-SetupDiagnostics([int]$RootPid, [string]$LogPath) {
  try {
    Write-Output ('PROCESS ROOT ' + $RootPid)
    Get-CimInstance Win32_Process |
      Where-Object {
        $_.ProcessId -eq $RootPid -or $_.ParentProcessId -eq $RootPid -or
        $_.Name -match 'Weasel|powershell'
      } |
      ForEach-Object {
        Write-Output ('PROCESS ' + $_.ProcessId + ' ppid=' + $_.ParentProcessId + ' ' +
          $_.Name + ' | ' + $_.CommandLine)
      }
    Get-Process | Where-Object { $_.MainWindowTitle } |
      ForEach-Object { Write-Output ('WINDOW ' + $_.Id + ' ' + $_.ProcessName + ' | ' + $_.MainWindowTitle) }
  } catch { Write-Output ('DIAG ERROR: ' + $_) }
  if ($LogPath -and (Test-Path -LiteralPath $LogPath)) {
    Write-Output "Installer log: $LogPath"
    Get-Content -LiteralPath $LogPath -Tail 80
  }
}

function Invoke-Setup([string]$Path, [string]$Arguments) {
  $logPath = $null
  if ($Path -match '(?i)(?:-installer|unins\d+)\.exe$') {
    $logPath = Join-Path ([IO.Path]::GetTempPath()) ("weasel-ci-{0}.log" -f [guid]::NewGuid())
    $Arguments += ' /LOG="' + $logPath + '"'
  }
  Write-Output ('Running: ' + $Path + ' ' + $Arguments)
  # Start-Process in Windows PowerShell appends a space to the argument string.
  $process = [Diagnostics.Process]::Start($Path, $Arguments)
  # Wait only for setup; the server it starts is expected to keep running.
  $waited = 0
  while (-not $process.WaitForExit(10000)) {
    $waited += 10
    Write-Output ('Still waiting after ' + $waited + 's: ' + $Path)
    if ($waited -ge 90) { Write-SetupDiagnostics $process.Id $logPath; $process.Kill(); throw 'Setup timed out.' }
  }
  if ($process.ExitCode -ne 0) {
    Write-SetupDiagnostics $process.Id $logPath
    throw ('Setup failed with exit code ' + $process.ExitCode)
  }
  Write-Output 'Setup completed.'
}

function Get-MachinePath {
  (Get-Item -LiteralPath $machineEnvironment).GetValue(
    'Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
}

# Get-Item returns a read-only RegistryKey. Open explicitly for writing
# on the disposable runner and preserve the original registry value type.
function Set-MachinePath([string]$Value) {
  $key = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey(
    'SYSTEM\CurrentControlSet\Control\Session Manager\Environment', $true)
  if (!$key) { throw 'Cannot open the runner machine environment for writing.' }
  try { $key.SetValue('Path', $Value, $originalPathKind) }
  finally { $key.Dispose() }
}

function Add-PathEntry([string]$Path, [string]$Entry) {
  if ($Path -eq '') { return $Entry }
  return "$Path;$Entry"
}

function Assert-MachinePath([string]$Expected) {
  $actual = Get-MachinePath
  if ($actual -cne $Expected) {
    throw ("System PATH differs from expected. Expected '$Expected'; actual '$actual'.")
  }
  if ((Get-Item -LiteralPath $machineEnvironment).GetValueKind('Path') -ne $originalPathKind) {
    throw 'Installer changed the PATH registry value type.'
  }
}

function Get-LanguageState($languages = (Get-WinUserLanguageList)) {
  return ($languages | ForEach-Object {
      $_.LanguageTag + ':' + ($_.InputMethodTips -join ',')
    }) -join ';'
}

# Use the Unicode Shell Link interface directly. WScript.Shell can silently
# return an empty shortcut for localized filenames on a non-matching ACP.
Add-Type -Path (Join-Path $PSScriptRoot 'WindowsShortcut.cs')

function Test-SameInstalledPath([string]$Actual, [string]$Expected) {
  if (!$Actual -or !(Test-Path -LiteralPath $Actual -PathType Leaf) -or
      !(Test-Path -LiteralPath $Expected -PathType Leaf)) { return $false }
  return [WeaselPath]::LongPath($Actual) -ieq [WeaselPath]::LongPath($Expected)
}

function Assert-InstalledDocs([string]$Directory) {
  $docs = Join-Path $Directory 'docs'
  foreach ($name in @('LICENSE.txt', 'README.txt', 'README-UPSTREAM.txt', 'COPYING-plum-rs.txt', 'COPYING-rime-ice.txt',
                      'COPYING-WinSparkle.txt', 'COPYING-WinSparkle-expat.txt',
                      'COPYING-FluentSystemIcons.txt')) {
    if (!(Test-Path -LiteralPath (Join-Path $docs $name) -PathType Leaf) -or
        (Test-Path -LiteralPath (Join-Path $Directory $name))) {
      throw ('Incorrect installed documentation layout: ' + $name)
    }
  }

  $programs = [Environment]::GetFolderPath('CommonPrograms')
  $found = 0
  foreach ($name in @('Weasel\Weasel Manual.lnk',
                      '小狼毫输入法\【小狼毫】说明书.lnk',
                      '小狼毫輸入法\【小狼毫】說明書.lnk',
                      'Weasel 入力メソッド\Weasel マニュアル.lnk',
                      'Weasel 입력기\Weasel 사용 설명서.lnk')) {
    $shortcut = Join-Path $programs $name
    if (Test-Path -LiteralPath $shortcut) {
      $target = [WeaselShortcut]::Read($shortcut).TargetPath
      $expectedTarget = Join-Path $docs 'README.txt'
      Write-Output ("Manual shortcut: '$shortcut' -> '$target' (expected '$expectedTarget')")
      if (!(Test-SameInstalledPath $target $expectedTarget)) {
        throw ("The manual shortcut does not target docs\README.txt: '$target' (expected '$expectedTarget')")
      }
      $found++
    }
  }
  if ($found -ne 1) { throw ('Expected exactly one Start menu manual shortcut; found ' + $found) }
}

function Assert-InstalledCli([string]$Directory) {
  foreach ($file in 'WeaselServer.exe', 'weasel-config.exe', 'weasel-config-ui.exe', 'rime.dll', 'weasel.dll', 'weaselx64.dll') {
    Assert-WeaselSignature (Join-Path $Directory $file)
  }
  if ($env:WEASEL_SIGNING_REQUIRE_TRUST -eq '1') {
    $uninstallers = @(Get-ChildItem -LiteralPath $Directory -Filter 'unins*.exe' -File)
    if (!$uninstallers.Count) { throw 'Missing signed uninstaller' }
    foreach ($uninstaller in $uninstallers) { Assert-WeaselSignature $uninstaller.FullName }
  }
  $identity = @(Get-Content -LiteralPath (Join-Path $Directory 'metadata\rabbit-update.txt'))
  if (Test-Path -LiteralPath (Join-Path $Directory 'rabbit-update.txt')) { throw 'Unexpected old root update identity' }
  if (($identity -join '|') -cne 'rabbit-update-v1|x64|ice|classic|installer') {
    throw "Incorrect installed update identity: $($identity -join '|')"
  }
  foreach ($manifest in 'rabbit-bundle.manifest', '.rabbit-bundle-installed.manifest') {
    if (!(Test-Path -LiteralPath (Join-Path $Directory ('metadata\' + $manifest)) -PathType Leaf)) {
      throw "Missing installed bundle ownership inventory: $manifest"
    }
    if (Test-Path -LiteralPath (Join-Path $Directory $manifest)) { throw "Unexpected old root inventory: $manifest" }
  }
  foreach ($file in @('data\rime_ice.schema.yaml', 'data\rime_ice.dict.yaml', 'data\lua\lunar.db', 'data\lua\rabbit\smart_corner_quotes.lua', 'data\weasel.yaml', 'data\rabbit.yaml')) {
    if (!(Test-Path -LiteralPath (Join-Path $Directory $file) -PathType Leaf)) {
      throw ('Missing bundled Rime Ice or Rabbit resource: ' + $file)
    }
  }
  if ((Get-Content -LiteralPath (Join-Path $Directory 'data\default.yaml') -Raw) -notmatch '(?m)^  page_size: 6(?:\s|$)') {
    throw 'The bundled candidate count is not six.'
  }
  $cli = Join-Path $Directory 'weasel-config.exe'
  if (!(Test-Path -LiteralPath $cli -PathType Leaf)) {
    throw 'The independent configuration CLI was not installed.'
  }
  $version = & $cli --version
  if ($LASTEXITCODE -ne 0 -or $version -notmatch '^weasel-config \d+\.\d+\.\d+') {
    throw ('The installed configuration CLI failed: ' + $version)
  }
  $profileRows = & $cli profile list
  if ($LASTEXITCODE -ne 0) { throw 'The installed profile CLI failed.' }
  $expectedProfileRows = @(
    # The International cmdlet returns the entire generic list as one pipeline
    # object. Enumerate explicitly to associate each TIP with its own language.
    foreach ($entry in (Get-WinUserLanguageList)) {
      if ($entry.InputMethodTips.Count -eq 0) {
        "$($entry.LanguageTag)`t( none )"
      } else {
        foreach ($tip in $entry.InputMethodTips) { "$($entry.LanguageTag)`t$tip" }
      }
    }
  )
  $defaultTip = (Get-WinDefaultInputMethodOverride).InputMethodTip
  if (-not $defaultTip) { $defaultTip = '(automatic)' }
  $expectedProfileRows += "default override`t$defaultTip"
  if (($profileRows -join "`n") -ine ($expectedProfileRows -join "`n")) {
    throw ("The installed profile CLI did not report the Windows language list." +
      "`nExpected:`n" + ($expectedProfileRows -join "`n") +
      "`nActual:`n" + ($profileRows -join "`n"))
  }
  $program = & $cli folder path program
  if ($LASTEXITCODE -ne 0 -or $program -ine $Directory) {
    throw 'The CLI did not resolve the installed program directory.'
  }
  $user = & $cli folder path user
  if ($LASTEXITCODE -ne 0 -or !$user) {
    throw 'The CLI did not resolve the installed user directory.'
  }
  foreach ($file in @($engineCompiledDefault, 'build\rabbit.yaml')) {
    if (!(Test-Path -LiteralPath (Join-Path $user $file) -PathType Leaf)) {
      throw ('Installation did not deploy the workspace: ' + $file)
    }
  }
}

function Assert-InstalledServer([string]$Directory) {
  if (!(Test-Path -LiteralPath (Join-Path $Directory 'WeaselServer.exe') -PathType Leaf)) {
    throw 'WeaselServer was not installed.'
  }
  # Both registry views need the corresponding TSF payload even though the
  # setup implementation now resides in the native-architecture CLI.
  foreach ($pair in @(
      @{ Installed = "$env:WINDIR\System32\weasel.dll"; Source = 'weaselx64.dll' },
      @{ Installed = "$env:WINDIR\SysWOW64\weasel.dll"; Source = 'weasel.dll' })) {
    if (!(Test-Path -LiteralPath $pair.Installed) -or
        (Get-FileHash -LiteralPath $pair.Installed).Hash -ne
        (Get-FileHash -LiteralPath (Join-Path $Directory $pair.Source)).Hash) {
      throw ('Incorrect system TSF payload: ' + $pair.Installed)
    }
  }
  foreach ($obsolete in @('start_service.bat', 'stop_service.bat', 'WeaselLanguageProfile.ps1', 'WeaselSetup.exe')) {
    if (Test-Path -LiteralPath (Join-Path $Directory $obsolete)) {
      throw ('Retired runtime file was installed: ' + $obsolete)
    }
  }
}

function Assert-ShortcutIcons([string]$Directory, [string]$Folder) {
  $links = @(Get-ChildItem -LiteralPath $Folder -Filter '*.lnk' |
    ForEach-Object { [WeaselShortcut]::Read($_.FullName) })
  $expected = @{
    'update.ico' = @('WeaselServer.exe', '/update')
    'uninstall.ico' = @('unins*.exe', '')
    'manual.ico' = @('README.txt', '')
    'settings.ico' = @('weasel-config-ui.exe', '')
  }
  foreach ($name in $expected.Keys) {
    $icon = Join-Path (Join-Path $Directory 'icons') $name
    if (!(Test-Path -LiteralPath $icon -PathType Leaf)) {
      throw ('Missing shortcut icon: ' + $name)
    }
    $matching = @($links | Where-Object {
      ($_.IconIndex -eq 0) -and (Test-SameInstalledPath $_.IconLocation $icon)
    })
    if ($matching.Count -ne 1 -or
        (Split-Path $matching[0].TargetPath -Leaf) -inotlike $expected[$name][0] -or
        $matching[0].Arguments -ne $expected[$name][1]) {
      throw ('Incorrect shortcut icon or target: ' + $name + '; actual: ' + ($links | ConvertTo-Json -Compress))
    }
  }
}

function Assert-SettingsShortcut([string]$Directory) {
  $configUI = Join-Path $Directory 'weasel-config-ui.exe'
  if (!(Test-Path -LiteralPath $configUI)) { throw 'Settings UI was not installed.' }
  if (Test-Path -LiteralPath (Join-Path $Directory 'WeaselDeployer.exe')) {
    throw 'Retired Deployer was installed.'
  }

  $programs = [Environment]::GetFolderPath('CommonPrograms')
  $groups = @(
    @('Weasel', 'Weasel Settings', 'Weasel Dictionary Manager', 'Weasel Sync User Profile',
      'Weasel Deploy', 'Weasel User Folder', 'Weasel App Folder', 'Weasel Installation Preference'),
    @('小狼毫输入法', '【小狼毫】输入法设定', '【小狼毫】用户词典管理', '【小狼毫】用户资料同步',
      '【小狼毫】重新部署', '【小狼毫】用户文件夹', '【小狼毫】程序文件夹', '【小狼毫】安装选项'),
    @('小狼毫輸入法', '【小狼毫】輸入法設定', '【小狼毫】用戶詞典管理', '【小狼毫】用戶資料同步',
      '【小狼毫】重新部署', '【小狼毫】用戶文件夾', '【小狼毫】程序文件夾', '【小狼毫】安裝選項'),
    @('Weasel 入力メソッド', 'Weasel 設定'),
    @('Weasel 입력기', 'Weasel 설정')
  )
  foreach ($group in $groups) {
    $folder = Join-Path $programs $group[0]
    $settingsPath = Join-Path $folder ($group[1] + '.lnk')
    if (!(Test-Path -LiteralPath $settingsPath)) { continue }

    $settings = [WeaselShortcut]::Read($settingsPath)
    if (!(Test-SameInstalledPath $settings.TargetPath $configUI) -or $settings.Arguments -ne '') {
      throw ("The Settings shortcut does not open GPUI directly: '$($settings.TargetPath)' (expected '$configUI'), arguments '$($settings.Arguments)'")
    }
    Assert-ShortcutIcons $Directory $folder
    foreach ($obsolete in ($group | Select-Object -Skip 2)) {
      if (Test-Path -LiteralPath (Join-Path $folder ($obsolete + '.lnk'))) {
        throw ('Redundant Start menu shortcut: ' + $obsolete)
      }
    }
    return
  }
  throw 'The Start menu Settings shortcut was not installed.'
}

$originalMachinePath = Get-MachinePath
$originalPathKind = (Get-Item -LiteralPath $machineEnvironment).GetValueKind('Path')
$pathSentinel = "$env:SystemDrive\weasel CI PATH fixture $([guid]::NewGuid())"
$originalLanguages = Get-WinUserLanguageList
$originalDisplayLanguage = Get-WinUILanguageOverride
$originalInputMethod = Get-WinDefaultInputMethodOverride

try {
  $languages = New-WinUserLanguageList 'zh-CN'
  $languages.Add('en-US')
  Set-WinUserLanguageList $languages -Force
  $expectedLanguages = Get-WinUserLanguageList
  [void]$expectedLanguages[0].InputMethodTips.Add($tipWeasel)
  $expected = Get-LanguageState $expectedLanguages
  # A clean silent install must work without any saved setup preferences.
  $preferences = Get-ItemProperty -Path 'HKCU:\Software\Rime\Weasel' -ErrorAction SilentlyContinue
  if ($preferences -and ($preferences.PSObject.Properties['Profile'] -or
                        $preferences.PSObject.Properties['Hant'])) {
    throw 'The clean-install test unexpectedly has saved Weasel preferences.'
  }
  Invoke-Setup $Installer '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-'
  Assert-MachinePath $originalMachinePath
  if (Test-Path -LiteralPath $pathOwnerKey) {
    if ((Get-ItemProperty $pathOwnerKey -ErrorAction SilentlyContinue).OwnedPathEntry) { throw 'PATH was enabled by default.' }
  }
  if ((Get-ItemProperty 'HKCU:\Software\Rime\Weasel').Profile -ne 'hans') {
    throw 'A clean silent install did not save the default profile.'
  }
  if ((Get-LanguageState) -ne $expected) {
    throw ('Installation changed other language settings. Expected: ' + $expected +
      '; actual: ' + (Get-LanguageState))
  }

  $updatePreferences = 'HKCU:\Software\Rime\Weasel\Updates'
  if ((Get-ItemProperty $updatePreferences).CheckForUpdates -cne '1' -or
      (Get-Item $updatePreferences).GetValueKind('CheckForUpdates') -ne 'String') {
    throw 'First installation did not enable automatic update checks by default.'
  }
  # Simulate a prior Inno install's DWORD opt-out. WinSparkle reads REG_SZ.
  # Upgrades must migrate the type and preserve the choice.
  New-ItemProperty $updatePreferences -Name CheckForUpdates -PropertyType DWord -Value 0 -Force | Out-Null

  $installDirectory = (Get-ItemProperty $registryPath).WeaselRoot
  $unmanagedData = Join-Path $installDirectory 'data\weasel-ci-unmanaged.txt'
  Set-Content -LiteralPath $unmanagedData -Value 'unmanaged fixture'
  $plum = Join-Path $installDirectory 'rime-install.exe'
  Assert-InstalledDocs $installDirectory
  Assert-InstalledCli $installDirectory
  Assert-InstalledServer $installDirectory
  if (!(Test-Path -LiteralPath $plum)) {
    throw 'The independent plum-rs executable was not installed.'
  }
  $plumVersion = & $plum --version
  if ($LASTEXITCODE -ne 0 -or $plumVersion -notmatch '^rime-install \d+\.\d+\.\d+$') {
    throw ('The installed plum-rs executable failed: ' + $plumVersion)
  }
  foreach ($obsolete in @('rime-install.bat', 'rime-install-config.bat', '7z.exe',
                            '7z.dll', 'curl.exe', 'curl-ca-bundle.crt', 'COPYING-curl.txt',
                            '7-zip-license.txt')) {
    if (Test-Path -LiteralPath (Join-Path $installDirectory $obsolete)) {
      throw ('The old plum runtime dependency was installed: ' + $obsolete)
    }
  }
  Assert-SettingsShortcut $installDirectory
  $setup = Join-Path $installDirectory 'weasel-config.exe'
  # The CLI must replace system DLLs even though the previous TSF install remains.
  Remove-ItemProperty $registryPath -Name WeaselRoot
  Invoke-Setup $setup 'setup install --language hans'
  Write-Output ('After reinstalling: ' + (Get-LanguageState))
  if ((Get-ItemProperty $registryPath).WeaselRoot -ne $installDirectory) {
    throw 'setup install skipped reinstalling the existing text service.'
  }

  # Simulate the retired runtime scripts left by an earlier installation.
  foreach ($obsolete in @('start_service.bat', 'stop_service.bat', 'WeaselLanguageProfile.ps1', 'WeaselSetup.exe')) {
    Set-Content -LiteralPath (Join-Path $installDirectory $obsolete) -Value 'legacy fixture'
  }

  # First upgrade explicitly changes both preferences; the second must retain
  # them without arguments. All fixture data lives on the disposable runner.
  $originalUserDir = & $setup user-dir get
  $customUserDir = Join-Path ([IO.Path]::GetTempPath()) ('weasel custom user ' + [guid]::NewGuid())
  if (Test-Path -LiteralPath $customUserDir) { throw 'Custom directory fixture already exists.' }
  # Check existing IMEs before removing Pinyin; removal disables its TSF profile.
  foreach ($tips in @(@($tipPinyin, $tipWeasel), @($tipWeasel))) {
    if ($tips.Count -eq 1) {
      # This fixture is test-only: remove Pinyin without invoking Weasel's
      # uninstall command for another vendor's input method.
      $languageList = Get-WinUserLanguageList
      foreach ($entry in $languageList) {
        [void]$entry.InputMethodTips.Remove($tipPinyin)
      }
      Set-WinUserLanguageList $languageList -Force
      # Some Windows builds discard the remaining third-party TIP when
      # removing the Microsoft IME. Establish the intended fixture again
      # through the real profile CLI, and still require exactly one TIP.
      if ((Get-WinUserLanguageList)[0].InputMethodTips -inotcontains $tipWeasel) {
        $cli = Join-Path $installDirectory 'weasel-config.exe'
        & $cli profile enable --language hans
        if ($LASTEXITCODE -ne 0) { throw 'Failed to enable the Weasel-only fixture.' }
      }
    }
    $expected = Get-LanguageState
    $configured = Get-WinUserLanguageList
    if (($configured[0].InputMethodTips -join ',') -ne ($tips -join ',')) {
      throw ('The test input methods were not configured. Expected: ' +
        ($tips -join ',') + '; actual: ' + (Get-LanguageState))
    }
    $displayLanguage = Get-WinUILanguageOverride
    $inputMethod = Get-WinDefaultInputMethodOverride

    $arguments = '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-'
    if ($tips.Count -eq 2) {
      $arguments += ' /MERGETASKS=addpath /LANG=ja /USERDIR="' + $customUserDir + '" /DISPLAYLANGUAGE=en-US'
      $expectedSettings = 'Weasel 入力メソッド\Weasel 設定.lnk'
    } else {
      $arguments += ' /LANG=ko'
      $expectedSettings = 'Weasel 입력기\Weasel 설정.lnk'
    }
    Invoke-Setup $Installer $arguments
    if ($tips.Count -eq 2) {
      Assert-MachinePath (Add-PathEntry $originalMachinePath $installDirectory)
      if ((Get-ItemProperty $pathOwnerKey).OwnedPathEntry -cne $installDirectory) {
        throw 'Installer did not record ownership of the PATH entry.'
      }
      # A later PATH edit must survive deselection and uninstall.
      Set-MachinePath (Add-PathEntry (Get-MachinePath) $pathSentinel)
      $pathWithWeasel = Add-PathEntry (Add-PathEntry $originalMachinePath $installDirectory) $pathSentinel
      $pathWithoutWeasel = Add-PathEntry $originalMachinePath $pathSentinel
      $oldProcessPath = $env:Path
      try {
        $env:Path = [Environment]::ExpandEnvironmentVariables((Get-MachinePath))
        if ((Get-Command weasel-config.exe -ErrorAction Stop).Source -ine (Join-Path $installDirectory 'weasel-config.exe')) {
          throw 'PATH did not expose the installed command-line tool.'
        }
        & weasel-config.exe --version
        if ($LASTEXITCODE -ne 0) { throw 'PATH-resolved CLI failed.' }
      } finally { $env:Path = $oldProcessPath }
    } else {
      # This upgrade does not pass a PATH task override; it must inherit it.
      Assert-MachinePath $pathWithWeasel
    }
    if (!(Test-Path -LiteralPath (Join-Path ([Environment]::GetFolderPath('CommonPrograms')) $expectedSettings))) {
      throw ('Missing localized Settings shortcut: ' + $expectedSettings)
    }
    if ($tips.Count -eq 1 -and (Test-Path -LiteralPath (Join-Path ([Environment]::GetFolderPath('CommonPrograms')) 'Weasel 入力メソッド\Weasel 設定.lnk'))) {
      throw 'Upgrade left the previous Japanese Settings shortcut.'
    }
    $actualUserDir = & $setup user-dir get
    if ($LASTEXITCODE -ne 0 -or $actualUserDir -ine $customUserDir) {
      throw ('Upgrade did not select or preserve the user directory: ' + $actualUserDir)
    }
    $actualLanguage = & $setup language get
    if ($LASTEXITCODE -ne 0 -or $actualLanguage -ne 'en-US') {
      throw ('Upgrade did not select or preserve the display language: ' + $actualLanguage)
    }
    if (!(Test-Path -LiteralPath (Join-Path $originalUserDir $engineCompiledDefault))) {
      throw 'Changing the user directory removed existing configuration files.'
    }
    Assert-InstalledDocs (Get-ItemProperty $registryPath).WeaselRoot
    Assert-InstalledCli (Get-ItemProperty $registryPath).WeaselRoot
    Assert-InstalledServer (Get-ItemProperty $registryPath).WeaselRoot
    if ((Get-ItemProperty 'HKCU:\Software\Rime\Weasel').Profile -ne 'hans') {
      throw 'Upgrade did not preserve the saved input profile.'
    }
    if ((Get-ItemProperty $updatePreferences).CheckForUpdates -cne '0' -or
        (Get-Item $updatePreferences).GetValueKind('CheckForUpdates') -ne 'String') {
      throw 'Upgrade re-enabled automatic update checks after the user opted out.'
    }
    Assert-SettingsShortcut (Get-ItemProperty $registryPath).WeaselRoot

    if ((Get-LanguageState) -ne $expected) {
      throw ('Upgrade changed input methods. Before: ' + $expected +
        '; after: ' + (Get-LanguageState))
    }
    if ((Get-WinUILanguageOverride).Name -ne $displayLanguage.Name) {
      throw 'Upgrade changed the display language override.'
    }
    if ((Get-WinDefaultInputMethodOverride).InputMethodTip -ne $inputMethod.InputMethodTip) {
      throw 'Upgrade changed the default input method override.'
    }
  }

  # Shared IMM files must survive upgrades for accounts that have not migrated.
  $layoutPath = 'HKLM:\SYSTEM\CurrentControlSet\Control\Keyboard Layouts\E0FE0804'
  $otherLayoutPath = 'HKLM:\SYSTEM\CurrentControlSet\Control\Keyboard Layouts\E0FD0804'
  $preloadPath = 'HKCU:\Keyboard Layout\Preload'
  $substitutesPath = 'HKCU:\Keyboard Layout\Substitutes'
  $files = @("$env:WINDIR\System32\weasel.ime", "$env:WINDIR\SysWOW64\weasel.ime")
  foreach ($action in @('upgrade', 'uninstall')) {
    $createdPaths = @()
    $createdValues = @()
    try {
      foreach ($path in @($layoutPath, $otherLayoutPath) + $files) {
        if (Test-Path -LiteralPath $path) {
          throw ('A legacy test fixture already exists: ' + $path)
        }
      }
      New-Item -Path $layoutPath -Force | Out-Null
      $createdPaths += $layoutPath
      New-ItemProperty -LiteralPath $layoutPath -Name 'Ime File' -Value 'weasel.ime' | Out-Null
      New-Item -Path $otherLayoutPath -Force | Out-Null
      $createdPaths += $otherLayoutPath
      New-ItemProperty -LiteralPath $otherLayoutPath -Name 'Ime File' -Value 'other.ime' | Out-Null
      foreach ($file in $files) {
        Set-Content -LiteralPath $file -Value 'Legacy cleanup test'
        $createdPaths += $file
      }
      if (-not (Test-Path $substitutesPath)) {
        New-Item -Path $substitutesPath | Out-Null
      }
      if ((Get-Item $substitutesPath).GetValueNames() -contains 'DFFE0804') {
        throw 'The legacy test alias already exists.'
      }
      New-ItemProperty -LiteralPath $substitutesPath -Name 'DFFE0804' -Value 'E0FE0804' | Out-Null
      $createdValues += ,@($substitutesPath, 'DFFE0804')
      $preload = Get-Item $preloadPath
      $last = ($preload.GetValueNames() | Where-Object { $_ -match '^[1-9][0-9]*$' } |
        ForEach-Object { [int]$_ } | Measure-Object -Maximum).Maximum
      foreach ($id in @('E0FE0804', 'DFFE0804')) {
        $last++
        New-ItemProperty -LiteralPath $preloadPath -Name "$last" -Value $id | Out-Null
        $createdValues += ,@($preloadPath, "$last")
      }

      if ($action -eq 'upgrade') {
        Invoke-Setup $Installer '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /MERGETASKS=!addpath'
        Assert-MachinePath $pathWithoutWeasel
        if ((Get-ItemProperty $pathOwnerKey -ErrorAction SilentlyContinue).OwnedPathEntry) {
          throw 'Deselecting PATH did not remove its ownership marker.'
        }
        # Select it in a subsequent upgrade again so the uninstaller exercises
        # the same owned-entry removal with an unrelated PATH edit.
        Invoke-Setup $Installer '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /MERGETASKS=addpath'
        Assert-MachinePath (Add-PathEntry $pathWithoutWeasel $installDirectory)
        if ((Get-LanguageState) -ne $expected) {
          throw 'Legacy cleanup changed the existing TSF input methods.'
        }
      } else {
        $uninstaller = @(Get-ChildItem -LiteralPath $installDirectory -Filter 'unins*.exe' -File)
        if ($uninstaller.Count -ne 1) { throw 'The Inno Setup uninstaller was not found.' }
        Invoke-Setup $uninstaller[0].FullName '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'
        Assert-MachinePath $pathWithoutWeasel
        if (!(Test-Path -LiteralPath (Join-Path $customUserDir $engineCompiledDefault))) {
          throw 'Uninstall removed the custom user data directory.'
        }
        foreach ($owned in 'data\default.yaml', 'data\rime_ice.schema.yaml', 'metadata\.rabbit-bundle-installed.manifest') {
          if (Test-Path -LiteralPath (Join-Path $installDirectory $owned)) {
            throw "Uninstall left managed resource: $owned"
          }
        }
        if (!(Test-Path -LiteralPath $unmanagedData -PathType Leaf)) {
          throw 'Bundle cleanup removed an unmanaged shared-data file.'
        }
        if (Test-Path -LiteralPath (Join-Path $installDirectory 'weasel-config.exe')) {
          throw 'Uninstall did not remove the installed CLI.'
        }
        $remainingTips = @(
          foreach ($entry in (Get-WinUserLanguageList)) {
            foreach ($tip in $entry.InputMethodTips) { $tip }
          }
        )
        if ($remainingTips -icontains $tipWeasel) {
          throw 'Uninstall left the Weasel input method enabled.'
        }
      }
      foreach ($path in @($layoutPath) + $files) {
        if ((Test-Path -LiteralPath $path) -ne ($action -eq 'upgrade')) {
          throw ('Unexpected shared legacy resource after ' + $action + ': ' + $path)
        }
      }
      if ((Get-Item $otherLayoutPath).GetValue('Ime File') -ne 'other.ime') {
        throw 'Legacy cleanup removed another input method.'
      }
      if ((Get-Item $substitutesPath).GetValue('DFFE0804')) {
        throw 'Legacy cleanup left a keyboard layout alias.'
      }
      $preload = Get-Item $preloadPath
      if (@($preload.GetValueNames() | ForEach-Object { $preload.GetValue($_) } |
          Where-Object { $_ -in @('E0FE0804', 'DFFE0804') }).Count) {
        throw 'Legacy cleanup left a preloaded keyboard layout.'
      }
    } finally {
      foreach ($value in $createdValues) {
        $key = Get-Item -LiteralPath $value[0] -ErrorAction SilentlyContinue
        if ($key -and $key.GetValue($value[1]) -in @('E0FE0804', 'DFFE0804')) {
          Remove-ItemProperty -LiteralPath $value[0] -Name $value[1]
        }
      }
      foreach ($path in $createdPaths) {
        if (Test-Path -LiteralPath $path) {
          Remove-Item -LiteralPath $path -Force
        }
      }
    }
  }

} finally {
  Set-MachinePath $originalMachinePath
  Set-WinUserLanguageList $originalLanguages -Force
  if ($null -eq $originalDisplayLanguage) {
    Set-WinUILanguageOverride
  } else {
    Set-WinUILanguageOverride -Language $originalDisplayLanguage
  }
  if ($null -eq $originalInputMethod) {
    Set-WinDefaultInputMethodOverride
  } else {
    Set-WinDefaultInputMethodOverride -InputTip $originalInputMethod.InputMethodTip
  }
}

Write-Output 'Weasel upgrade preserved language settings and shared IMM resources; uninstall cleaned them.'
