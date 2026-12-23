@echo off
setlocal DisableDelayedExpansion
set "oldcp="
for /f "tokens=2 delims=:" %%C in ('chcp') do for /f %%P in ("%%C") do set "oldcp=%%P"
chcp 65001 >nul
set "language=en"
set "culture="
for /f %%L in ('""%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "$PSUICulture""') do set "culture=%%L"
if /i "%culture%"=="zh-CN" set "language=zh"
if /i "%culture%"=="zh-SG" set "language=zh"
if /i "%culture%"=="zh-Hans" set "language=zh"
if /i "%culture:~0,8%"=="zh-Hans-" set "language=zh"
for %%A in ("%~1" "%~2" "%~3") do (
  if /i "%%~A"=="--help" goto help
  if /i "%%~A"=="-h" goto help
)
if "%language%"=="zh" (echo 正在安装小狼毫便携版。请以普通用户身份运行，安装时将自动请求管理员权限。) else echo Installing portable Weasel. Run as a normal user; administrator permission will be requested when needed.
rem Installed packages have their own upgrade and uninstall records.
for %%K in (Rime.Weasel_is1 Weasel) do (
  for %%V in (32 64) do (
    "%SystemRoot%\System32\reg.exe" query "HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\%%K" /reg:%%V >nul 2>&1
    if not errorlevel 1 goto installed
  )
)
set "registered32="
set "registered64="
for /f "tokens=1,2,*" %%A in ('""%SystemRoot%\System32\reg.exe" query HKLM\Software\Rime\Weasel /v WeaselRoot /reg:32" 2^>nul') do if /i "%%A"=="WeaselRoot" set "registered32=%%C"
for /f "tokens=1,2,*" %%A in ('""%SystemRoot%\System32\reg.exe" query HKLM\Software\Rime\Weasel /v WeaselRoot /reg:64" 2^>nul') do if /i "%%A"=="WeaselRoot" set "registered64=%%C"
for %%D in ("%~dp0.") do set "current=%%~fD"
if defined registered32 for %%D in ("%registered32%\.") do set "registered32=%%~fD"
if defined registered64 for %%D in ("%registered64%\.") do set "registered64=%%~fD"
setlocal EnableDelayedExpansion
if defined registered64 if /i not "!registered64!"=="!current!" goto inconsistent
if not defined registered32 goto normal
if /i "!registered32!"=="!current!" goto normal
if defined registered64 goto inconsistent
if "%language%"=="zh" (
  echo 检测到已注册的小狼毫目录与当前目录不同。
  echo 已注册目录：!registered32!
  echo 当前目录：!current!
) else (
  echo Weasel is registered in a different directory.
  echo Registered directory: !registered32!
  echo Current directory: !current!
)
if "%language%"=="zh" (
  echo 继续将注销旧目录的输入法并从当前目录重新注册。不会移动或删除任何用户数据。
  "%SystemRoot%\System32\choice.exe" /C YN /N /M "是否继续？[Y/N]"
) else (
  echo Continuing unregisters the previous copy and registers this directory. User files will not be moved or deleted.
  "%SystemRoot%\System32\choice.exe" /C YN /N /M "Continue? [Y/N]"
)
if errorlevel 2 goto cancelled
if not errorlevel 1 goto cancelled
rem Never bypass the normal portable CLI privilege/platform checks.
setlocal DisableDelayedExpansion
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "$ErrorActionPreference='Stop'; $p=[Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent()); $arch=(Get-ItemProperty -LiteralPath 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment' -Name PROCESSOR_ARCHITECTURE).PROCESSOR_ARCHITECTURE; $build=(Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion' -Name CurrentBuildNumber).CurrentBuildNumber; if ($p.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator) -or $arch -ne 'AMD64' -or [int]$build -lt 18362 -or ($env:current+'\userdata').Length -ge 260) { exit 1 }"
if errorlevel 1 goto unsupported
rem Validate the local payload and documented language option before unregistering.
for %%F in (weasel-config.exe weasel.dll weaselx64.dll WeaselServer.exe rime.dll data\default.yaml data\weasel.yaml) do (
  if not exist "%~dp0%%F" (
    if "%language%"=="zh" (echo 当前便携版文件不完整：%%F) else echo Missing portable package file: %%F
    set "result=1"
    goto done
  )
)
if "%~1"=="" goto migrate
if /i not "%~1"=="--language" goto invalidArgs
if not "%~3"=="" goto invalidArgs
for %%L in (hans hant hongkong macau singapore) do if /i "%~2"=="%%L" goto migrate
goto invalidArgs
:migrate
"%~dp0WeaselServer.exe" /quit
set "result=%errorlevel%"
if not "%result%"=="0" goto done
"%~dp0weasel-config.exe" setup uninstall
set "result=%errorlevel%"
if not "%result%"=="0" goto done
call :removeStartup
set "result=%errorlevel%"
if not "%result%"=="0" goto done
goto normal
:invalidArgs
if "%language%"=="zh" (echo 请使用 install.bat 或 install.bat --language [地区]。) else echo Use install.bat or install.bat --language [region].
set "result=1"
goto done

:normal
setlocal DisableDelayedExpansion
"%~dp0weasel-config.exe" setup portable-install %*
set "result=%errorlevel%"
if not "%result%"=="0" goto done
set "server=%~dp0WeaselServer.exe"
setlocal EnableDelayedExpansion
"%SystemRoot%\System32\reg.exe" add "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v WeaselPortableServer /t REG_SZ /d "\"!server!\"" /f >nul
set "result=%errorlevel%"
if not "%result%"=="0" if "%language%"=="zh" (echo 无法设置登录自启动。) else echo Failed to register automatic startup.
:done
if "%result%"=="0" (
  if "%language%"=="zh" (echo 安装完成，小狼毫将在登录 Windows 后自动启动。) else echo Installation complete. Weasel will start at Windows sign-in.
) else (
  if "%language%"=="zh" (echo 安装失败，请检查上方的错误信息。按任意键退出。) else echo Installation failed. Check the error above. Press any key to exit.
  pause >nul
)
goto finish

:help
"%~dp0weasel-config.exe" setup portable-install %*
set "result=%errorlevel%"

:finish
if defined oldcp chcp %oldcp% >nul
exit /b %result%

:installed
if "%language%"=="zh" (echo 检测到普通安装版。请先使用 Windows 应用设置或原卸载器卸载。) else echo An installer-managed copy exists. Uninstall it using Windows Settings or its original uninstaller first.
set "result=1"
goto done

:inconsistent
if "%language%"=="zh" (echo 检测到旧版或不一致的系统注册。请先使用原版本注销输入法。) else echo Legacy or inconsistent registration detected. Unregister it with the original version first.
set "result=1"
goto done

:unsupported
if "%language%"=="zh" (echo 请在原生 x64 Windows 10 1903 或更高版本中以普通用户身份运行。) else echo Run as a normal user on native x64 Windows 10 1903 or later.
set "result=1"
goto done

:cancelled
if "%language%"=="zh" (echo 已取消操作，未修改旧注册。) else echo Cancelled. The previous registration was not changed.
set "result=1"
goto finish

:removeStartup
"%SystemRoot%\System32\reg.exe" query "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v WeaselPortableServer >nul 2>&1
if errorlevel 1 exit /b 0
"%SystemRoot%\System32\reg.exe" delete "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v WeaselPortableServer /f >nul
exit /b %errorlevel%
