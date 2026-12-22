; Weasel installation orchestration. The CLI owns installation commands;
; the x86 native helper implements the Windows registration mechanics.
#ifndef WEASEL_VERSION
#define WEASEL_VERSION "0.18.0"
#endif
#ifndef WEASEL_BUILD
#define WEASEL_BUILD "0"
#endif
#ifndef WEASEL_PRODUCT_VERSION
#define WEASEL_PRODUCT_VERSION WEASEL_VERSION + "." + WEASEL_BUILD
#endif

[Setup]
AppId=Rime.Weasel
AppName=Weasel
AppVerName={cm:GroupName} {#WEASEL_VERSION}
AppVersion={#WEASEL_VERSION}.{#WEASEL_BUILD}
AppPublisher=式恕堂
AppPublisherURL=https://rime.im/
AppSupportURL=https://rime.im/docs/
DefaultDirName={code:DefaultInstallDir}
DefaultGroupName={cm:GroupName}
UsePreviousGroup=no
DisableProgramGroupPage=yes
PrivilegesRequired=admin
SetupArchitecture=x64
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.22000
WizardStyle=modern dynamic
DisableWelcomePage=yes
LicenseFile=LICENSE.txt
SetupIconFile=..\resource\weasel.ico
UninstallDisplayName={cm:GroupName}
UninstallDisplayIcon={app}\WeaselServer.exe
UninstallFilesDir={app}
Compression=lzma2/max
SolidCompression=yes
OutputDir=archives
OutputBaseFilename=weasel-{#WEASEL_PRODUCT_VERSION}-installer
VersionInfoVersion={#WEASEL_VERSION}.{#WEASEL_BUILD}
VersionInfoProductTextVersion={#WEASEL_PRODUCT_VERSION}
VersionInfoProductName=Weasel
VersionInfoDescription=小狼毫輸入法
VersionInfoCompany=式恕堂
VersionInfoCopyright=Copyleft RIME Developers
CloseApplications=yes
RestartApplications=no
SetupLogging=yes
UninstallLogging=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "zhcn"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"
Name: "zhtw"; MessagesFile: "compiler:Languages\ChineseTraditional.isl"

[CustomMessages]
en.GroupName=Weasel
zhcn.GroupName=小狼毫输入法
zhtw.GroupName=小狼毫輸入法
en.Manual=Weasel Manual
zhcn.Manual=【小狼毫】说明书
zhtw.Manual=【小狼毫】說明書
en.Settings=Weasel Settings
zhcn.Settings=【小狼毫】输入法设定
zhtw.Settings=【小狼毫】輸入法設定
en.Server=Weasel Server
zhcn.Server=小狼毫算法服务
zhtw.Server=小狼毫算法服務
en.Update=Weasel Check for Updates
zhcn.Update=【小狼毫】检查新版本
zhtw.Update=【小狼毫】檢查新版本
en.InputProfile=Input method region
zhcn.InputProfile=输入法注册地区
zhtw.InputProfile=輸入法註冊地區
en.InputProfileDescription=Choose the Windows input language for Weasel.
zhcn.InputProfileDescription=选择小狼毫在 Windows 中使用的输入语言。
zhtw.InputProfileDescription=選擇小狼毫在 Windows 中使用的輸入語言。
en.InputProfileHint=This does not change your Rime schemes or Windows display language.
zhcn.InputProfileHint=这不会更改 Rime 输入方案或 Windows 显示语言。
zhtw.InputProfileHint=這不會變更 Rime 輸入方案或 Windows 顯示語言。
en.ProfileConflict=Windows already contains a Chinese language of the same script. To use a different region, change the preferred language in Windows Settings first.
zhcn.ProfileConflict=Windows 已有同一字形的其他中文语言。如需更改地区，请先在 Windows 设置中更改首选语言。
zhtw.ProfileConflict=Windows 已有同一字形的其他中文語言。如需變更地區，請先在 Windows 設定中變更首選語言。
en.InvalidProfile=Invalid /PROFILE parameter. Choose hans, hant, hongkong, macau or singapore.
zhcn.InvalidProfile=/PROFILE 参数无效，请指定 hans、hant、hongkong、macau 或 singapore。
zhtw.InvalidProfile=/PROFILE 參數無效，請指定 hans、hant、hongkong、macau 或 singapore。
en.ProfileHans=Chinese (Simplified, China)
zhcn.ProfileHans=中文（简体，中国大陆）
zhtw.ProfileHans=中文（簡體，中國大陸）
en.ProfileHant=Chinese (Traditional, Taiwan)
zhcn.ProfileHant=中文（繁体，中国台湾）
zhtw.ProfileHant=中文（繁體，中國臺灣）
en.ProfileHongkong=Chinese (Traditional, Hong Kong)
zhcn.ProfileHongkong=中文（繁体，中国香港）
zhtw.ProfileHongkong=中文（繁體，中國香港）
en.ProfileMacau=Chinese (Traditional, Macao)
zhcn.ProfileMacau=中文（繁体，中国澳门）
zhtw.ProfileMacau=中文（繁體，中國澳門）
en.ProfileSingapore=Chinese (Simplified, Singapore)
zhcn.ProfileSingapore=中文（简体，新加坡）
zhtw.ProfileSingapore=中文（簡體，新加坡）
en.Uninstall=Uninstall Weasel
zhcn.Uninstall=卸载小狼毫
zhtw.Uninstall=卸載小狼毫
en.StartMenu=Create Start menu shortcuts
zhcn.StartMenu=创建开始菜单快捷方式
zhtw.StartMenu=建立開始功能表捷徑
en.AutoUpdate=Automatically check for updates
zhcn.AutoUpdate=自动检查版本更新
zhtw.AutoUpdate=自動檢查版本更新
en.ExistingDirectory=To preserve your input method configuration, upgrade in the existing installation directory.
zhcn.ExistingDirectory=为保留输入法配置，请在现有安装目录中升级。
zhtw.ExistingDirectory=為保留輸入法設定，請在現有安裝目錄中升級。
en.OperationFailed=Weasel operation failed. See the installation log.
zhcn.OperationFailed=小狼毫操作失败，请检查安装日志。
zhtw.OperationFailed=小狼毫操作失敗，請檢查安裝記錄。

[Tasks]
Name: "startmenu"; Description: "{cm:StartMenu}"
Name: "autoupdate"; Description: "{cm:AutoUpdate}"; Flags: unchecked; Check: ShouldOfferAutoUpdate

[Files]
Source: "WeaselSetup.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "WeaselServer.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "weasel-config.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "weasel-config-ui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "rime-install.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "weasel.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "weaselx64.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "rime.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "WinSparkle.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE.txt"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "README.txt"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "COPYING-plum-rs.txt"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "COPYING-WinSparkle.txt"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "COPYING-WinSparkle-expat.txt"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "..\resource\shortcut-icons\*.ico"; DestDir: "{app}\icons"; Flags: ignoreversion
Source: "..\resource\shortcut-icons\fluent\LICENSE"; DestDir: "{app}\docs"; DestName: "COPYING-FluentSystemIcons.txt"; Flags: ignoreversion
Source: "data\*"; DestDir: "{app}\data"; Flags: ignoreversion recursesubdirs createallsubdirs

[InstallDelete]
Type: files; Name: "{app}\icons\install.ico"
Type: files; Name: "{app}\start_service.bat"
Type: files; Name: "{app}\stop_service.bat"
Type: files; Name: "{app}\WeaselLanguageProfile.ps1"
Type: files; Name: "{app}\WeaselDeployer.exe"
Type: files; Name: "{app}\rime-install.bat"
Type: files; Name: "{app}\rime-install-config.bat"
Type: files; Name: "{app}\7z.exe"
Type: files; Name: "{app}\7z.dll"
Type: files; Name: "{app}\curl.exe"
Type: files; Name: "{app}\curl-ca-bundle.crt"
Type: files; Name: "{app}\COPYING-curl.txt"
Type: files; Name: "{app}\7-zip-license.txt"

[Icons]
Name: "{group}\{cm:Manual}"; Filename: "{app}\docs\README.txt"; IconFilename: "{app}\icons\manual.ico"; Tasks: startmenu
Name: "{group}\{cm:Settings}"; Filename: "{app}\weasel-config-ui.exe"; WorkingDir: "{app}"; IconFilename: "{app}\icons\settings.ico"; Tasks: startmenu
Name: "{group}\{cm:Server}"; Filename: "{app}\WeaselServer.exe"; WorkingDir: "{app}"; Tasks: startmenu
Name: "{group}\{cm:Update}"; Filename: "{app}\WeaselServer.exe"; Parameters: "/update"; WorkingDir: "{app}"; IconFilename: "{app}\icons\update.ico"; Tasks: startmenu
Name: "{group}\{cm:Uninstall}"; Filename: "{uninstallexe}"; IconFilename: "{app}\icons\uninstall.ico"; Tasks: startmenu

[Registry]
Root: HKLM64; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "WeaselServer"; ValueData: """{app}\WeaselServer.exe"""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Rime\Weasel\Updates"; ValueType: dword; ValueName: "CheckForUpdates"; ValueData: "1"; Tasks: autoupdate; Check: ShouldOfferAutoUpdate
Root: HKCU; Subkey: "Software\Rime\Weasel\Updates"; ValueType: dword; ValueName: "CheckForUpdates"; ValueData: "0"; Tasks: not autoupdate; Check: ShouldOfferAutoUpdate

[Code]
const
  WeaselKey = 'Software\Rime\Weasel';
  LegacyUninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\Weasel';

var
  ExistingDir: String;
  WasUpgrade: Boolean;
  OfferAutoUpdate: Boolean;
  SetupFailed: Boolean;
  ProfilePage: TWizardPage;
  ProfileCombo: TNewComboBox;
  ForcedProfile: String;

function GetUserDefaultUILanguage: Word;
  external 'GetUserDefaultUILanguage@kernel32.dll stdcall';
function GetUserDefaultLCID: Cardinal;
  external 'GetUserDefaultLCID@kernel32.dll stdcall';
function GetUserGeoID(GeoClass: Integer): Integer;
  external 'GetUserGeoID@kernel32.dll stdcall';

function ProfileIndex(const Profile: String): Integer;
begin
  Result := -1;
  if CompareText(Profile, 'hans') = 0 then Result := 0
  else if CompareText(Profile, 'hant') = 0 then Result := 1
  else if CompareText(Profile, 'hongkong') = 0 then Result := 2
  else if CompareText(Profile, 'macau') = 0 then Result := 3
  else if CompareText(Profile, 'singapore') = 0 then Result := 4;
end;

function ProfileName(Index: Integer): String;
begin
  case Index of
    1: Result := 'hant';
    2: Result := 'hongkong';
    3: Result := 'macau';
    4: Result := 'singapore';
  else
    Result := 'hans';
  end;
end;

function ProfileFromLangID(Lang: Cardinal): Integer;
begin
  case Lang and $ffff of
    $0804: Result := 0;
    $0404: Result := 1;
    $0c04: Result := 2;
    $1404: Result := 3;
    $1004: Result := 4;
  else
    Result := -1;
  end;
end;

function ProfileFromTag(const Tag: String): Integer;
var
  Value: String;
begin
  Value := Lowercase(Tag);
  Result := -1;
  if (Value = 'zh-cn') or (Value = 'zh-hans-cn') then Result := 0
  else if (Value = 'zh-tw') or (Value = 'zh-hant-tw') then Result := 1
  else if (Value = 'zh-hk') or (Value = 'zh-hant-hk') then Result := 2
  else if (Value = 'zh-mo') or (Value = 'zh-hant-mo') then Result := 3
  else if (Value = 'zh-sg') or (Value = 'zh-hans-sg') then Result := 4;
end;

function NextLanguage(var Languages: String): String;
var
  Separator: Integer;
begin
  Separator := Pos(#0, Languages);
  if Separator = 0 then begin
    Result := Languages;
    Languages := '';
  end else begin
    Result := Copy(Languages, 1, Separator - 1);
    Delete(Languages, 1, Separator);
  end;
end;

function ProfileFamily(Index: Integer): Integer;
begin
  Result := -1;
  if (Index = 0) or (Index = 4) then Result := 0
  else if (Index >= 1) and (Index <= 3) then Result := 1;
end;

function HasConflictingLanguage(Index: Integer): Boolean;
var
  Languages, Tag: String;
  Current, Family: Integer;
begin
  Result := False;
  if not RegQueryMultiStringValue(HKCU, 'Control Panel\International\User Profile',
                                  'Languages', Languages) then Exit;
  while Languages <> '' do begin
    Tag := Lowercase(NextLanguage(Languages));
    Current := ProfileFromTag(Tag);
    if Current = Index then begin
      Result := False;
      Exit;
    end;
    Family := ProfileFamily(Current);
    if (Tag = 'zh-hans') or (Pos('zh-hans-', Tag) = 1) then Family := 0
    else if (Tag = 'zh-hant') or (Pos('zh-hant-', Tag) = 1) then Family := 1;
    if Family = ProfileFamily(Index) then Result := True;
  end;
end;

function DetectProfile: Integer;
var
  Languages: String;
begin
  { Prefer the current user's existing Chinese input language. This is a
    read-only hint; the locale and home-region APIs also work if absent. }
  if RegQueryMultiStringValue(HKCU, 'Control Panel\International\User Profile',
                             'Languages', Languages) then begin
    while Languages <> '' do begin
      Result := ProfileFromTag(NextLanguage(Languages));
      if Result >= 0 then Exit;
    end;
  end;
  Result := ProfileFromLangID(GetUserDefaultUILanguage);
  if Result >= 0 then Exit;
  Result := ProfileFromLangID(GetUserDefaultLCID);
  if Result >= 0 then Exit;
  { GEOCLASS_NATION: the configured Windows country/region, not GPS. }
  case GetUserGeoID(16) of
    45: Result := 0;
    237: Result := 1;
    104: Result := 2;
    151: Result := 3;
    215: Result := 4;
  else
    Result := 0;
  end;
end;

function DefaultProfile: Integer;
var
  Saved: String;
  LegacyHant: Cardinal;
begin
  Result := ProfileIndex(ForcedProfile);
  if Result >= 0 then Exit;
  if RegQueryStringValue(HKCU, WeaselKey, 'Profile', Saved) then begin
    Result := ProfileIndex(Saved);
    if Result >= 0 then Exit;
  end;
  if RegQueryDWordValue(HKCU, WeaselKey, 'Hant', LegacyHant) then begin
    if LegacyHant <> 0 then Result := 1 else Result := 0;
    Exit;
  end;
  Result := DetectProfile;
end;

procedure InitializeWizard;
var
  Hint: TNewStaticText;
begin
  ProfilePage := CreateCustomPage(wpSelectDir, CustomMessage('InputProfile'),
                                   CustomMessage('InputProfileDescription'));
  ProfileCombo := TNewComboBox.Create(ProfilePage);
  ProfileCombo.Parent := ProfilePage.Surface;
  ProfileCombo.Style := csDropDownList;
  ProfileCombo.Width := ProfilePage.SurfaceWidth;
  ProfileCombo.Top := ScaleY(8);
  ProfileCombo.Items.Add(CustomMessage('ProfileHans'));
  ProfileCombo.Items.Add(CustomMessage('ProfileHant'));
  ProfileCombo.Items.Add(CustomMessage('ProfileHongkong'));
  ProfileCombo.Items.Add(CustomMessage('ProfileMacau'));
  ProfileCombo.Items.Add(CustomMessage('ProfileSingapore'));
  ProfileCombo.ItemIndex := DefaultProfile;
  Hint := TNewStaticText.Create(ProfilePage);
  Hint.Parent := ProfilePage.Surface;
  Hint.Top := ProfileCombo.Top + ProfileCombo.Height + ScaleY(12);
  Hint.Width := ProfilePage.SurfaceWidth;
  Hint.AutoSize := False;
  Hint.WordWrap := True;
  Hint.Caption := CustomMessage('InputProfileHint');
  Hint.Height := ScaleY(48);
end;

function FindExistingDirectory: String;
begin
  Result := '';
  if not RegQueryStringValue(HKLM32, WeaselKey, 'WeaselRoot', Result) then
    RegQueryStringValue(HKLM64, WeaselKey, 'WeaselRoot', Result);
  if (Result = '') or not DirExists(Result) then
    Result := '';
end;

function DefaultInstallDir(Param: String): String;
begin
  Result := FindExistingDirectory;
  if Result = '' then
    Result := ExpandConstant('{autopf}\Rime\weasel-' + '{#WEASEL_VERSION}');
end;

function InitializeSetup: Boolean;
begin
  ExistingDir := FindExistingDirectory;
  WasUpgrade := ExistingDir <> '';
  OfferAutoUpdate := not RegValueExists(HKCU, WeaselKey + '\Updates', 'CheckForUpdates');
  ForcedProfile := ExpandConstant('{param:PROFILE|}');
  Result := (ForcedProfile = '') or (ProfileIndex(ForcedProfile) >= 0);
  if not Result then
    SuppressibleMsgBox(CustomMessage('InvalidProfile'), mbError, MB_OK, IDOK);
end;

function ShouldOfferAutoUpdate: Boolean;
begin
  Result := OfferAutoUpdate;
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  { Preserve existing installation data in place across upgrades. }
  Result := (WasUpgrade and (PageID = wpSelectDir)) or
            ((PageID = ProfilePage.ID) and (WizardSilent or (ForcedProfile <> '')));
end;

function RunProcess(const Root, Name, Args: String): Boolean;
var
  ResultCode: Integer;
begin
  Result := ExecAndLogOutput(AddBackslash(Root) + Name, Args, Root, SW_HIDE,
                             ewWaitUntilTerminated, ResultCode, nil);
  if not Result then
    Log(Format('Could not start %s: %d', [Name, ResultCode]))
  else if ResultCode <> 0 then begin
    Log(Format('%s exited with %d', [Name, ResultCode]));
    Result := False;
  end;
end;

procedure StopServer(const Root: String);
begin
  if FileExists(AddBackslash(Root) + 'WeaselServer.exe') then begin
    { /quit may return a failure if no server is running. Inno's
      Restart Manager still checks whether the files are locked. }
    RunProcess(Root, 'WeaselServer.exe', '/quit');
    Sleep(500);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if WasUpgrade and
     (CompareText(RemoveBackslashUnlessRoot(ExistingDir), RemoveBackslashUnlessRoot(WizardDirValue)) <> 0) then begin
    Result := CustomMessage('ExistingDirectory');
    Exit;
  end;
  if HasConflictingLanguage(ProfileCombo.ItemIndex) then begin
    Result := CustomMessage('ProfileConflict');
    Exit;
  end;
  StopServer(WizardDirValue);
end;

procedure RemoveLegacyShortcuts;
var
  Root: String;
begin
  Root := ExpandConstant('{commonprograms}\Weasel\');
  DeleteFile(Root + 'Weasel Installation Preference.lnk');
  DeleteFile(Root + 'Weasel Dictionary Manager.lnk');
  DeleteFile(Root + 'Weasel Sync User Profile.lnk');
  DeleteFile(Root + 'Weasel Deploy.lnk');
  DeleteFile(Root + 'Weasel User Folder.lnk');
  DeleteFile(Root + 'Weasel App Folder.lnk');
  Root := ExpandConstant('{commonprograms}\小狼毫输入法\');
  DeleteFile(Root + '【小狼毫】安装选项.lnk');
  DeleteFile(Root + '【小狼毫】用户词典管理.lnk');
  DeleteFile(Root + '【小狼毫】用户资料同步.lnk');
  DeleteFile(Root + '【小狼毫】重新部署.lnk');
  DeleteFile(Root + '【小狼毫】用户文件夹.lnk');
  DeleteFile(Root + '【小狼毫】程序文件夹.lnk');
  Root := ExpandConstant('{commonprograms}\小狼毫輸入法\');
  DeleteFile(Root + '【小狼毫】安裝選項.lnk');
  DeleteFile(Root + '【小狼毫】用戶詞典管理.lnk');
  DeleteFile(Root + '【小狼毫】用戶資料同步.lnk');
  DeleteFile(Root + '【小狼毫】重新部署.lnk');
  DeleteFile(Root + '【小狼毫】用戶文件夾.lnk');
  DeleteFile(Root + '【小狼毫】程序文件夾.lnk');
end;

procedure RetireNsis(const Root: String);
begin
  { Do not execute the old uninstaller: it would unregister TSF and
    Windows might add a fallback IME. Retire only the known NSIS entry. }
  if RegKeyExists(HKLM32, LegacyUninstallKey) then begin
    DeleteFile(AddBackslash(Root) + 'uninstall.exe');
    RegDeleteKeyIncludingSubkeys(HKLM32, LegacyUninstallKey);
    RegDeleteValue(HKLM32, WeaselKey, 'InstallDir');
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Root, Profile: String;
  ResultCode: Integer;
begin
  if CurStep <> ssPostInstall then Exit;
  Root := ExpandConstant('{app}');
  Profile := ProfileName(ProfileCombo.ItemIndex);
  Log('Selected Weasel input profile: ' + Profile);
  SetupFailed := not RunProcess(Root, 'weasel-config.exe',
                                'setup install --language ' + Profile);
  if not SetupFailed then
    SetupFailed := not RunProcess(Root, 'weasel-config.exe', 'deploy');
  if SetupFailed then begin
    SetupFailed := True;
    RaiseException(CustomMessage('OperationFailed'));
    Exit;
  end;
  RetireNsis(Root);
  RemoveLegacyShortcuts;
  { Run the normal server as the installing user, not an elevated background
    process. If Setup was itself explicitly elevated, the original token is
    unavailable and Inno uses the same current credentials. }
  if not ExecAsOriginalUser(AddBackslash(Root) + 'WeaselServer.exe', '', Root,
                           SW_HIDE, ewNoWait, ResultCode) then
    Log(Format('Unable to start WeaselServer.exe: %d', [ResultCode]));
end;

function GetCustomSetupExitCode: Integer;
begin
  if SetupFailed then Result := 1 else Result := 0;
end;

function NeedRestart: Boolean;
begin
  Result := WasUpgrade;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Root: String;
begin
  if CurUninstallStep = usUninstall then begin
    Root := ExpandConstant('{app}');
    StopServer(Root);
    if not RunProcess(Root, 'weasel-config.exe', 'setup uninstall') then begin
      SuppressibleMsgBox(CustomMessage('OperationFailed'), mbError, MB_OK, IDOK);
      Abort;
    end;
  end;
end;

function UninstallNeedRestart: Boolean;
begin
  Result := True;
end;
