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

#ifndef WEASEL_ARCH
#define WEASEL_ARCH "x64"
#endif
#ifndef WEASEL_FLAVOR
#define WEASEL_FLAVOR "ice"
#endif

[Setup]
#ifdef WEASEL_SIGNING
SignTool=RabbitAuthenticode
SignedUninstaller=yes
#endif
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
UsePreviousTasks=yes
ChangesEnvironment=yes
DisableProgramGroupPage=yes
PrivilegesRequired=admin
#if WEASEL_ARCH == "arm64"
; Native ARM64 applications, with the Inno x64 bootstrap running under emulation.
; Windows 11 24H2 dropped ARM32, which is not part of this distribution.
SetupArchitecture=x64
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
MinVersion=10.0.26100
#else
SetupArchitecture=x64
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.18362
#endif
WizardStyle=modern dynamic
DisableWelcomePage=yes
LicenseFile=docs\LICENSE.txt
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
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "ko"; MessagesFile: "compiler:Languages\Korean.isl"

[CustomMessages]
en.GroupName=Weasel
zhcn.GroupName=小狼毫输入法
zhtw.GroupName=小狼毫輸入法
ja.GroupName=Weasel 入力メソッド
ko.GroupName=Weasel 입력기
en.Manual=Weasel Manual
zhcn.Manual=【小狼毫】说明书
zhtw.Manual=【小狼毫】說明書
ja.Manual=Weasel マニュアル
ko.Manual=Weasel 사용 설명서
en.Settings=Weasel Settings
zhcn.Settings=【小狼毫】输入法设定
zhtw.Settings=【小狼毫】輸入法設定
ja.Settings=Weasel 設定
ko.Settings=Weasel 설정
en.Server=Weasel Server
zhcn.Server=小狼毫算法服务
zhtw.Server=小狼毫算法服務
ja.Server=Weasel サーバー
ko.Server=Weasel 서버
en.Update=Weasel Check for Updates
zhcn.Update=【小狼毫】检查新版本
zhtw.Update=【小狼毫】檢查新版本
ja.Update=Weasel の更新を確認
ko.Update=Weasel 업데이트 확인
en.InputSettings=Input method settings
zhcn.InputSettings=输入法设置
zhtw.InputSettings=輸入法設定
ja.InputSettings=入力メソッドの設定
ko.InputSettings=입력기 설정
en.InputSettingsDescription=Choose your input region and personal preferences.
zhcn.InputSettingsDescription=选择输入法注册地区和个人设置。
zhtw.InputSettingsDescription=選擇輸入法註冊地區及個人設定。
ja.InputSettingsDescription=入力言語の地域と個人設定を選択してください。
ko.InputSettingsDescription=입력 언어의 지역과 개인 설정을 선택하세요.
en.UserDirectory=User data directory
zhcn.UserDirectory=用户数据目录
zhtw.UserDirectory=使用者資料目錄
ja.UserDirectory=ユーザーデータフォルダー
ko.UserDirectory=사용자 데이터 폴더
en.UserDirectoryHint=Changing the directory does not move your existing data.
zhcn.UserDirectoryHint=修改目录不会迁移现有用户数据。
zhtw.UserDirectoryHint=變更目錄不會遷移現有使用者資料。
ja.UserDirectoryHint=フォルダーを変更しても既存のデータは移動しません。
ko.UserDirectoryHint=폴더를 변경해도 기존 데이터는 이동하지 않습니다.
en.UserDirectoryBrowse=Browse...
zhcn.UserDirectoryBrowse=浏览...
zhtw.UserDirectoryBrowse=瀏覽...
ja.UserDirectoryBrowse=参照...
ko.UserDirectoryBrowse=찾아보기...
en.UserDirectoryDefault=Use default
zhcn.UserDirectoryDefault=使用默认
zhtw.UserDirectoryDefault=使用預設
ja.UserDirectoryDefault=既定値に戻す
ko.UserDirectoryDefault=기본값 사용
en.InvalidUserDirectory=Enter an absolute Windows directory path, fewer than 260 UTF-16 characters.
zhcn.InvalidUserDirectory=请输入少于 260 个 UTF-16 字符的 Windows 绝对目录路径。
zhtw.InvalidUserDirectory=請輸入少於 260 個 UTF-16 字元的 Windows 絕對目錄路徑。
ja.InvalidUserDirectory=UTF-16 で 260 文字未満の Windows の絶対パスを入力してください。
ko.InvalidUserDirectory=UTF-16 기준 260자 미만의 Windows 절대 경로를 입력하세요.
en.DisplayLanguage=Application display language
zhcn.DisplayLanguage=应用显示语言
zhtw.DisplayLanguage=應用程式顯示語言
ja.DisplayLanguage=アプリの表示言語
ko.DisplayLanguage=앱 표시 언어
en.FollowSystem=Follow system
zhcn.FollowSystem=跟随系统
zhtw.FollowSystem=跟隨系統
ja.FollowSystem=システムに従う
ko.FollowSystem=시스템 설정 따르기
en.InvalidDisplayLanguage=Invalid /DISPLAYLANGUAGE parameter. Choose system, en-US, zh-Hans, zh-Hant, ja-JP or ko-KR.
zhcn.InvalidDisplayLanguage=/DISPLAYLANGUAGE 参数无效，请指定 system、en-US、zh-Hans、zh-Hant、ja-JP 或 ko-KR。
zhtw.InvalidDisplayLanguage=/DISPLAYLANGUAGE 參數無效，請指定 system、en-US、zh-Hans、zh-Hant、ja-JP 或 ko-KR。
ja.InvalidDisplayLanguage=/DISPLAYLANGUAGE の値が無効です。system、en-US、zh-Hans、zh-Hant、ja-JP、ko-KR のいずれかを指定してください。
ko.InvalidDisplayLanguage=/DISPLAYLANGUAGE 값이 잘못되었습니다. system, en-US, zh-Hans, zh-Hant, ja-JP, ko-KR 중 하나를 지정하세요.
en.InputProfile=Input method region
zhcn.InputProfile=输入法注册地区
zhtw.InputProfile=輸入法註冊地區
ja.InputProfile=入力言語の登録地域
ko.InputProfile=입력 언어 등록 지역
en.InputProfileHint=This does not change your Rime schemes or Windows display language.
zhcn.InputProfileHint=这不会更改 Rime 输入方案或 Windows 显示语言。
zhtw.InputProfileHint=這不會變更 Rime 輸入方案或 Windows 顯示語言。
ja.InputProfileHint=Rime の入力スキーマや Windows の表示言語は変更されません。
ko.InputProfileHint=Rime 입력 스키마나 Windows 표시 언어는 변경되지 않습니다.
en.ProfileConflict=Windows already contains a Chinese language of the same script. To use a different region, change the preferred language in Windows Settings first.
zhcn.ProfileConflict=Windows 已有同一字形的其他中文语言。如需更改地区，请先在 Windows 设置中更改首选语言。
zhtw.ProfileConflict=Windows 已有同一字形的其他中文語言。如需變更地區，請先在 Windows 設定中變更首選語言。
ja.ProfileConflict=Windows に同じ字体の別の中国語が設定されています。地域を変更する場合は、先に Windows の設定で優先する言語を変更してください。
ko.ProfileConflict=Windows에 같은 문자 체계의 다른 중국어가 이미 설정되어 있습니다. 지역을 변경하려면 먼저 Windows 설정에서 기본 언어 목록을 변경하세요.
en.InvalidProfile=Invalid /PROFILE parameter. Choose hans, hant, hongkong, macau or singapore.
zhcn.InvalidProfile=/PROFILE 参数无效，请指定 hans、hant、hongkong、macau 或 singapore。
zhtw.InvalidProfile=/PROFILE 參數無效，請指定 hans、hant、hongkong、macau 或 singapore。
ja.InvalidProfile=/PROFILE の値が無効です。hans、hant、hongkong、macau、singapore のいずれかを指定してください。
ko.InvalidProfile=/PROFILE 값이 잘못되었습니다. hans, hant, hongkong, macau, singapore 중 하나를 지정하세요.
en.ProfileHans=Chinese (Simplified, China)
zhcn.ProfileHans=中文（简体，中国大陆）
zhtw.ProfileHans=中文（簡體，中國大陸）
ja.ProfileHans=中国語（簡体字、中国）
ko.ProfileHans=중국어(간체, 중국)
en.ProfileHant=Chinese (Traditional, Taiwan)
zhcn.ProfileHant=中文（繁体，中国台湾）
zhtw.ProfileHant=中文（繁體，中國臺灣）
ja.ProfileHant=中国語（繁体字、台湾）
ko.ProfileHant=중국어(번체, 대만)
en.ProfileHongkong=Chinese (Traditional, Hong Kong)
zhcn.ProfileHongkong=中文（繁体，中国香港）
zhtw.ProfileHongkong=中文（繁體，中國香港）
ja.ProfileHongkong=中国語（繁体字、香港）
ko.ProfileHongkong=중국어(번체, 홍콩)
en.ProfileMacau=Chinese (Traditional, Macao)
zhcn.ProfileMacau=中文（繁体，中国澳门）
zhtw.ProfileMacau=中文（繁體，中國澳門）
ja.ProfileMacau=中国語（繁体字、マカオ）
ko.ProfileMacau=중국어(번체, 마카오)
en.ProfileSingapore=Chinese (Simplified, Singapore)
zhcn.ProfileSingapore=中文（简体，新加坡）
zhtw.ProfileSingapore=中文（簡體，新加坡）
ja.ProfileSingapore=中国語（簡体字、シンガポール）
ko.ProfileSingapore=중국어(간체, 싱가포르)
en.Uninstall=Uninstall Weasel
zhcn.Uninstall=卸载小狼毫
zhtw.Uninstall=卸載小狼毫
ja.Uninstall=Weasel のアンインストール
ko.Uninstall=Weasel 제거
en.StartMenu=Create Start menu shortcuts
zhcn.StartMenu=创建开始菜单快捷方式
zhtw.StartMenu=建立開始功能表捷徑
ja.StartMenu=スタートメニューにショートカットを作成する
ko.StartMenu=시작 메뉴에 바로 가기 만들기
en.AddPath=Add Weasel to PATH (enable command-line tools)
zhcn.AddPath=将小狼毫加入 PATH（启用命令行工具）
zhtw.AddPath=將小狼毫加入 PATH（啟用命令列工具）
ja.AddPath=Weasel を PATH に追加する（コマンドラインツールを有効にする）
ko.AddPath=Weasel을 PATH에 추가(명령줄 도구 사용)
en.UnsafePathDirectory=Adding to system PATH is only supported in the standard Program Files installation directory. Deselect the PATH task or use the standard directory.
zhcn.UnsafePathDirectory=仅标准 Program Files 安装目录支持加入系统 PATH。请取消选择 PATH 任务或使用标准目录。
zhtw.UnsafePathDirectory=僅標準 Program Files 安裝目錄支援加入系統 PATH。請取消選擇 PATH 任務或使用標準目錄。
ja.UnsafePathDirectory=システム PATH への追加は標準の Program Files インストール先のみ対応しています。PATH タスクを解除するか標準のフォルダーを使用してください。
ko.UnsafePathDirectory=시스템 PATH 추가는 표준 Program Files 설치 폴더만 지원합니다. PATH 작업을 해제하거나 표준 폴더를 사용하세요.
en.PathOperationFailed=The system PATH could not be updated. See the installation log.
zhcn.PathOperationFailed=无法更新系统 PATH，请检查安装日志。
zhtw.PathOperationFailed=無法更新系統 PATH，請檢查安裝記錄。
ja.PathOperationFailed=システム PATH を更新できませんでした。インストールログを確認してください。
ko.PathOperationFailed=시스템 PATH를 업데이트하지 못했습니다. 설치 로그를 확인하세요.
en.AutoUpdate=Automatically check for updates
zhcn.AutoUpdate=自动检查版本更新
zhtw.AutoUpdate=自動檢查版本更新
ja.AutoUpdate=更新を自動的に確認する
ko.AutoUpdate=자동으로 업데이트 확인
en.ExistingDirectory=To preserve your input method configuration, upgrade in the existing installation directory.
zhcn.ExistingDirectory=为保留输入法配置，请在现有安装目录中升级。
zhtw.ExistingDirectory=為保留輸入法設定，請在現有安裝目錄中升級。
ja.ExistingDirectory=入力メソッドの設定を保持するため、既存のインストール先にアップグレードしてください。
ko.ExistingDirectory=입력기 설정을 유지하려면 기존 설치 폴더에서 업그레이드하세요.
en.OperationFailed=Weasel operation failed. See the installation log.
zhcn.OperationFailed=小狼毫操作失败，请检查安装日志。
zhtw.OperationFailed=小狼毫操作失敗，請檢查安裝記錄。
ja.OperationFailed=Weasel の処理に失敗しました。インストールログを確認してください。
ko.OperationFailed=Weasel 작업에 실패했습니다. 설치 로그를 확인하세요.

[Tasks]
Name: "startmenu"; Description: "{cm:StartMenu}"
Name: "autoupdate"; Description: "{cm:AutoUpdate}"; Check: ShouldOfferAutoUpdate
Name: "addpath"; Description: "{cm:AddPath}"; Flags: unchecked

[Files]
Source: "WeaselServer.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "weasel-config.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "weasel-config-ui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "weasel-renderer.exe"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "rime-install.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "weasel.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "weaselx64.dll"; DestDir: "{app}"; Flags: ignoreversion
#if WEASEL_ARCH == "arm64"
Source: "weaselARM64.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "weaselARM64X.dll"; DestDir: "{app}"; Flags: ignoreversion
#endif
Source: "rime.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "WinSparkle.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "docs\LICENSE.txt"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "docs\README.txt"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "docs\README-UPSTREAM.txt"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "docs\COPYING-plum-rs.txt"; DestDir: "{app}\docs"; Flags: ignoreversion
#if WEASEL_FLAVOR == "ice"
Source: "docs\COPYING-rime-ice.txt"; DestDir: "{app}\docs"; Flags: ignoreversion uninsneveruninstall
#endif
Source: "docs\COPYING-WinSparkle.txt"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "docs\COPYING-WinSparkle-expat.txt"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "docs\COPYING-WIL.txt"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "..\resource\shortcut-icons\*.ico"; DestDir: "{app}\icons"; Flags: ignoreversion
Source: "docs\COPYING-FluentSystemIcons.txt"; DestDir: "{app}\docs"; Flags: ignoreversion
; Managed data is uninstalled by the manifest-aware helper, not by blind path deletion.
Source: "data\*"; DestDir: "{app}\data"; Flags: ignoreversion recursesubdirs createallsubdirs uninsneveruninstall
Source: "metadata\rabbit-bundle.manifest"; DestDir: "{app}\metadata"; Flags: ignoreversion
Source: "metadata\rabbit-update.txt"; DestDir: "{app}\metadata"; Flags: ignoreversion

[InstallDelete]
Type: files; Name: "{app}\WeaselSetup.exe"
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
Root: HKCU; Subkey: "Software\Rime\Weasel\Updates"; ValueType: string; ValueName: "CheckForUpdates"; ValueData: "1"; Tasks: autoupdate; Check: ShouldOfferAutoUpdate
Root: HKCU; Subkey: "Software\Rime\Weasel\Updates"; ValueType: string; ValueName: "CheckForUpdates"; ValueData: "0"; Tasks: not autoupdate; Check: ShouldOfferAutoUpdate
; WinSparkle 0.9.4 reads REG_SZ only. Migrate the previous Inno DWORD without changing its value.
Root: HKCU; Subkey: "Software\Rime\Weasel\Updates"; ValueType: string; ValueName: "CheckForUpdates"; ValueData: "{code:LegacyAutoUpdateValue}"; Check: ShouldMigrateAutoUpdate

[Code]
const
  WeaselKey = 'Software\Rime\Weasel';
  LegacyUninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\Weasel';

var
  ExistingDir: String;
  WasUpgrade: Boolean;
  OfferAutoUpdate: Boolean;
  MigrateAutoUpdate: Boolean;
  LegacyAutoUpdate: Cardinal;
  SetupFailed: Boolean;
  ProfilePage: TWizardPage;
  ProfileCombo: TNewComboBox;
  ForcedProfile: String;
  UserDirEdit: TNewEdit;
  DisplayLanguageCombo: TNewComboBox;
  OriginalUserDir, DefaultUserDir, ForcedUserDir, ForcedDisplayLanguage: String;
  OriginalDisplayLanguage: Integer;
  ResetUserDir: Boolean;

#include "install-path.iss"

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

function DisplayLanguageIndex(const Value: String): Integer;
begin
  Result := -1;
  if CompareText(Value, 'system') = 0 then Result := 0
  else if (CompareText(Value, 'en-US') = 0) or (CompareText(Value, 'eng') = 0) then Result := 1
  else if (CompareText(Value, 'zh-Hans') = 0) or (CompareText(Value, 'chs') = 0) then Result := 2
  else if (CompareText(Value, 'zh-Hant') = 0) or (CompareText(Value, 'cht') = 0) then Result := 3
  else if (CompareText(Value, 'ja-JP') = 0) or (CompareText(Value, 'jpn') = 0) then Result := 4
  else if (CompareText(Value, 'ko-KR') = 0) or (CompareText(Value, 'kor') = 0) then Result := 5;
end;

function DisplayLanguageName(Index: Integer): String;
begin
  case Index of
    1: Result := 'en-US';
    2: Result := 'zh-Hans';
    3: Result := 'zh-Hant';
    4: Result := 'ja-JP';
    5: Result := 'ko-KR';
  else
    Result := 'system';
  end;
end;

function ReadUserDirectory: String;
begin
  if not RegQueryStringValue(HKCU, WeaselKey, 'RimeUserDir', Result) or
     (Result = '') then
    Result := DefaultUserDir;
end;

function ReadDisplayLanguage: Integer;
var
  Value: String;
begin
  Result := 0;
  if RegQueryStringValue(HKCU, WeaselKey, 'Language', Value) then begin
    Result := DisplayLanguageIndex(Value);
    if Result < 0 then Result := 0;
  end;
end;

procedure BrowseUserDirectory(Sender: TObject);
var
  Directory: String;
begin
  Directory := UserDirEdit.Text;
  if BrowseForFolder(CustomMessage('UserDirectory'), Directory, True) then
    UserDirEdit.Text := Directory;
end;

procedure UseDefaultUserDirectory(Sender: TObject);
begin
  ResetUserDir := True;
  UserDirEdit.Text := DefaultUserDir;
end;

function AddSettingsLabel(const Caption: String; Top, Width, Height: Integer): TNewStaticText;
begin
  Result := TNewStaticText.Create(ProfilePage);
  Result.Parent := ProfilePage.Surface;
  Result.Top := Top;
  Result.Width := Width;
  Result.AutoSize := False;
  Result.WordWrap := True;
  Result.Caption := Caption;
  Result.Height := Height;
end;

procedure InitializeWizard;
var
  Browse, UseDefault: TNewButton;
  Row, ButtonWidth, Gap: Integer;
begin
  ProfilePage := CreateCustomPage(wpSelectDir, CustomMessage('InputSettings'),
                                   CustomMessage('InputSettingsDescription'));
  Gap := ScaleX(8);
  ButtonWidth := ScaleX(92);
  AddSettingsLabel(CustomMessage('InputProfile'), 0, ProfilePage.SurfaceWidth, ScaleY(18));
  ProfileCombo := TNewComboBox.Create(ProfilePage);
  ProfileCombo.Parent := ProfilePage.Surface;
  ProfileCombo.Style := csDropDownList;
  ProfileCombo.Width := ProfilePage.SurfaceWidth;
  ProfileCombo.Top := ScaleY(20);
  ProfileCombo.Items.Add(CustomMessage('ProfileHans'));
  ProfileCombo.Items.Add(CustomMessage('ProfileHant'));
  ProfileCombo.Items.Add(CustomMessage('ProfileHongkong'));
  ProfileCombo.Items.Add(CustomMessage('ProfileMacau'));
  ProfileCombo.Items.Add(CustomMessage('ProfileSingapore'));
  ProfileCombo.ItemIndex := DefaultProfile;
  Row := ProfileCombo.Top + ProfileCombo.Height + ScaleY(4);
  AddSettingsLabel(CustomMessage('InputProfileHint'), Row, ProfilePage.SurfaceWidth, ScaleY(28));

  Row := Row + ScaleY(32);
  AddSettingsLabel(CustomMessage('UserDirectory'), Row, ProfilePage.SurfaceWidth, ScaleY(18));
  UserDirEdit := TNewEdit.Create(ProfilePage);
  UserDirEdit.Parent := ProfilePage.Surface;
  UserDirEdit.Top := Row + ScaleY(20);
  UserDirEdit.Width := ProfilePage.SurfaceWidth - ButtonWidth - Gap;
  UserDirEdit.Text := OriginalUserDir;
  if ForcedUserDir <> '' then begin
    if CompareText(ForcedUserDir, 'default') = 0 then
      UseDefaultUserDirectory(nil)
    else
      UserDirEdit.Text := ForcedUserDir;
  end;

  Browse := TNewButton.Create(ProfilePage);
  Browse.Parent := ProfilePage.Surface;
  Browse.Top := UserDirEdit.Top;
  Browse.Left := UserDirEdit.Width + Gap;
  Browse.Width := ButtonWidth;
  Browse.Height := ScaleY(23);
  Browse.Caption := CustomMessage('UserDirectoryBrowse');
  Browse.OnClick := @BrowseUserDirectory;

  Row := UserDirEdit.Top + Browse.Height + ScaleY(4);
  AddSettingsLabel(CustomMessage('UserDirectoryHint'), Row,
                   UserDirEdit.Width, ScaleY(32));
  UseDefault := TNewButton.Create(ProfilePage);
  UseDefault.Parent := ProfilePage.Surface;
  UseDefault.Top := Row;
  UseDefault.Left := Browse.Left;
  UseDefault.Width := ButtonWidth;
  UseDefault.Height := Browse.Height;
  UseDefault.Caption := CustomMessage('UserDirectoryDefault');
  UseDefault.OnClick := @UseDefaultUserDirectory;

  Row := Row + ScaleY(36);
  AddSettingsLabel(CustomMessage('DisplayLanguage'), Row, ProfilePage.SurfaceWidth, ScaleY(18));
  DisplayLanguageCombo := TNewComboBox.Create(ProfilePage);
  DisplayLanguageCombo.Parent := ProfilePage.Surface;
  DisplayLanguageCombo.Style := csDropDownList;
  DisplayLanguageCombo.Width := ProfilePage.SurfaceWidth;
  DisplayLanguageCombo.Top := Row + ScaleY(20);
  DisplayLanguageCombo.Items.Add(CustomMessage('FollowSystem'));
  DisplayLanguageCombo.Items.Add('English');
  DisplayLanguageCombo.Items.Add('简体中文');
  DisplayLanguageCombo.Items.Add('繁體中文');
  DisplayLanguageCombo.Items.Add('日本語');
  DisplayLanguageCombo.Items.Add('한국어');
  DisplayLanguageCombo.ItemIndex := OriginalDisplayLanguage;
  if ForcedDisplayLanguage <> '' then
    DisplayLanguageCombo.ItemIndex := DisplayLanguageIndex(ForcedDisplayLanguage);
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
  MigrateAutoUpdate := RegQueryDWordValue(HKCU, WeaselKey + '\Updates',
                                         'CheckForUpdates', LegacyAutoUpdate);
  ForcedProfile := ExpandConstant('{param:PROFILE|}');
  ForcedUserDir := ExpandConstant('{param:USERDIR|}');
  ForcedDisplayLanguage := ExpandConstant('{param:DISPLAYLANGUAGE|}');
  DefaultUserDir := ExpandConstant('{userappdata}\Rime');
  OriginalUserDir := ReadUserDirectory;
  OriginalDisplayLanguage := ReadDisplayLanguage;
  Result := (ForcedProfile = '') or (ProfileIndex(ForcedProfile) >= 0);
  if not Result then begin
    SuppressibleMsgBox(CustomMessage('InvalidProfile'), mbError, MB_OK, IDOK);
    Exit;
  end;
  Result := (ForcedDisplayLanguage = '') or
            (DisplayLanguageIndex(ForcedDisplayLanguage) >= 0);
  if not Result then
    SuppressibleMsgBox(CustomMessage('InvalidDisplayLanguage'), mbError, MB_OK, IDOK);
end;

function ShouldOfferAutoUpdate: Boolean;
begin
  Result := OfferAutoUpdate;
end;

function ShouldMigrateAutoUpdate: Boolean;
begin
  Result := MigrateAutoUpdate;
end;

function LegacyAutoUpdateValue(Param: String): String;
begin
  if LegacyAutoUpdate = 0 then Result := '0' else Result := '1';
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  { Preserve existing installation data in place across upgrades. }
  Result := (WasUpgrade and (PageID = wpSelectDir)) or
            ((PageID = ProfilePage.ID) and WizardSilent);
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

function IsValidUserDirectory(const Directory: String): Boolean;
begin
  { The CLI remains authoritative; reject obvious invalid input before the
    installer changes any files or registration. UNC and drive roots work. }
  Result := False;
  if (Length(Directory) < 3) or (Length(Directory) >= 260) then Exit;
  Result := (Pos('"', Directory) = 0) and not FileExists(Directory) and
            ((Copy(Directory, 1, 2) = '\\') or
             ((Directory[2] = ':') and (Directory[3] = '\')));
end;

function SelectedUserDirectory: String;
begin
  Result := Trim(UserDirEdit.Text);
  StringChangeEx(Result, '/', '\', True);
  Result := RemoveBackslashUnlessRoot(Result);
end;

function QuoteDirectory(const Directory: String): String;
begin
  { Windows argv parsing treats a final backslash as escaping a quote. }
  Result := Directory;
  if (Length(Result) > 0) and (Result[Length(Result)] = '\') then
    Result := Result + '\';
  Result := '"' + Result + '"';
end;

function ApplyUserPreferences(const Root: String): Boolean;
var
  Directory: String;
begin
  Result := True;
  Directory := SelectedUserDirectory;
  if (CompareText(Directory, RemoveBackslashUnlessRoot(OriginalUserDir)) <> 0) or
     (ResetUserDir and (CompareText(Directory, DefaultUserDir) = 0)) then begin
    if CompareText(Directory, DefaultUserDir) = 0 then
      Result := RunProcess(Root, 'weasel-config.exe', 'user-dir reset')
    else
      Result := RunProcess(Root, 'weasel-config.exe', 'user-dir set ' + QuoteDirectory(Directory));
  end;
  if Result and (DisplayLanguageCombo.ItemIndex <> OriginalDisplayLanguage) then
    Result := RunProcess(Root, 'weasel-config.exe',
                         'language set ' + DisplayLanguageName(DisplayLanguageCombo.ItemIndex));
end;

function ValidateInputSettings: String;
begin
  Result := '';
  if HasConflictingLanguage(ProfileCombo.ItemIndex) then
    Result := CustomMessage('ProfileConflict')
  else if not IsValidUserDirectory(SelectedUserDirectory) then
    Result := CustomMessage('InvalidUserDirectory');
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  Error: String;
begin
  Result := True;
  if (CurPageID = wpSelectTasks) and WizardIsTaskSelected('addpath') and
     not StandardPathDirectory(WizardDirValue) then begin
    SuppressibleMsgBox(CustomMessage('UnsafePathDirectory'), mbError, MB_OK, IDOK);
    Result := False;
    Exit;
  end;
  if CurPageID = ProfilePage.ID then begin
    Error := ValidateInputSettings;
    if Error <> '' then begin
      SuppressibleMsgBox(Error, mbError, MB_OK, IDOK);
      Result := False;
    end;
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
  Result := ValidateInputSettings;
  if Result <> '' then Exit;
  if WizardIsTaskSelected('addpath') and not StandardPathDirectory(WizardDirValue) then begin
    Result := CustomMessage('UnsafePathDirectory');
    Exit;
  end;
  StopServer(WizardDirValue);
end;

procedure RemoveOtherLanguageShortcuts(const GroupName, Manual, Settings,
                                       Server, Update, Uninstall: String);
var
  Root: String;
begin
  if CompareText(GroupName, CustomMessage('GroupName')) = 0 then Exit;
  Root := AddBackslash(ExpandConstant('{commonprograms}')) + GroupName + '\';
  DeleteFile(Root + Manual + '.lnk');
  DeleteFile(Root + Settings + '.lnk');
  DeleteFile(Root + Server + '.lnk');
  DeleteFile(Root + Update + '.lnk');
  DeleteFile(Root + Uninstall + '.lnk');
  { Only remove an empty directory; user-created shortcuts are retained. }
  RemoveDir(Root);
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
  SetupFailed := not RunProcess(Root, 'weasel-config.exe', 'setup bundle-prune');
  if not SetupFailed then
    SetupFailed := not RunProcess(Root, 'weasel-config.exe',
                                  'setup install --language ' + Profile);
  if not SetupFailed then
    SetupFailed := not ApplyUserPreferences(Root);
  if not SetupFailed then
    SetupFailed := not RunProcess(Root, 'weasel-config.exe', 'deploy');
  if SetupFailed then begin
    SetupFailed := True;
    RaiseException(CustomMessage('OperationFailed'));
    Exit;
  end;
  if WizardIsTaskSelected('addpath') then
    SetupFailed := not AddOwnedPath(Root)
  else
    SetupFailed := not RemoveOwnedPath(Root);
  if SetupFailed then begin
    RaiseException(CustomMessage('PathOperationFailed'));
    Exit;
  end;
  RetireNsis(Root);
  RemoveLegacyShortcuts;
  if WizardIsTaskSelected('startmenu') then begin
    RemoveOtherLanguageShortcuts('Weasel', 'Weasel Manual', 'Weasel Settings',
      'Weasel Server', 'Weasel Check for Updates', 'Uninstall Weasel');
    RemoveOtherLanguageShortcuts('小狼毫输入法', '【小狼毫】说明书', '【小狼毫】输入法设定',
      '小狼毫算法服务', '【小狼毫】检查新版本', '卸载小狼毫');
    RemoveOtherLanguageShortcuts('小狼毫輸入法', '【小狼毫】說明書', '【小狼毫】輸入法設定',
      '小狼毫算法服務', '【小狼毫】檢查新版本', '卸載小狼毫');
    RemoveOtherLanguageShortcuts('Weasel 入力メソッド', 'Weasel マニュアル', 'Weasel 設定',
      'Weasel サーバー', 'Weasel の更新を確認', 'Weasel のアンインストール');
    RemoveOtherLanguageShortcuts('Weasel 입력기', 'Weasel 사용 설명서', 'Weasel 설정',
      'Weasel 서버', 'Weasel 업데이트 확인', 'Weasel 제거');
  end;
  { Run the normal server as the installing user, not an elevated background
    process. If Setup was itself explicitly elevated, the original token is
    unavailable and Inno uses the same current credentials. }
  { Do not pass SW_HIDE: it also hides WinSparkle's later update dialog.
    WeaselServer itself starts without a visible main window. }
  if not ExecAsOriginalUser(AddBackslash(Root) + 'WeaselServer.exe', '', Root,
                           SW_SHOWNORMAL, ewNoWait, ResultCode) then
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
    if not RunProcess(Root, 'weasel-config.exe', 'setup bundle-uninstall') then begin
      SuppressibleMsgBox(CustomMessage('OperationFailed'), mbError, MB_OK, IDOK);
      Abort;
    end;
    if not RemoveOwnedPath(Root) then begin
      SuppressibleMsgBox(CustomMessage('PathOperationFailed'), mbError, MB_OK, IDOK);
      Abort;
    end;
  end;
end;

function UninstallNeedRestart: Boolean;
begin
  Result := True;
end;
