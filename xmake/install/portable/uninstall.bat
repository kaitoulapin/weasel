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
if "%language%"=="zh" (echo 正在卸载小狼毫便携版。用户数据将被保留，注销时将自动请求管理员权限。) else echo Uninstalling portable Weasel. User data will be retained; administrator permission will be requested when needed.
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
  echo 如果已移动便携版，继续将注销旧目录的系统注册。不会删除任何用户数据。
  "%SystemRoot%\System32\choice.exe" /C YN /N /M "是否继续？[Y/N]"
) else (
  echo If you moved the portable directory, continue to unregister the old location. User files will be retained.
  "%SystemRoot%\System32\choice.exe" /C YN /N /M "Continue? [Y/N]"
)
if errorlevel 2 goto cancelled
if not errorlevel 1 goto cancelled
rem Never bypass the normal portable CLI privilege/platform checks.
setlocal DisableDelayedExpansion
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "$ErrorActionPreference='Stop'; $p=[Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent()); $arch=(Get-ItemProperty -LiteralPath 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment' -Name PROCESSOR_ARCHITECTURE).PROCESSOR_ARCHITECTURE; $build=(Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion' -Name CurrentBuildNumber).CurrentBuildNumber; if ($p.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator) -or $arch -ne 'AMD64' -or [int]$build -lt 18362) { exit 1 }"
if errorlevel 1 goto unsupported
if not "%~1"=="" (
  set "result=1"
  goto done
)
if not exist "%~dp0WeaselServer.exe" (
  set "result=1"
  goto done
)
rem Remember whether the old user-data setting actually belongs to this copy.
set "oldUser="
for /f "tokens=1,2,*" %%A in ('""%SystemRoot%\System32\reg.exe" query HKCU\Software\Rime\Weasel /v RimeUserDir" 2^>nul') do if /i "%%A"=="RimeUserDir" set "oldUser=%%C"
setlocal EnableDelayedExpansion
if /i "!oldUser!"=="!registered32!\userdata" (set "resetUser=yes") else set "resetUser=no"
setlocal DisableDelayedExpansion
"%~dp0WeaselServer.exe" /quit
set "result=%errorlevel%"
if not "%result%"=="0" goto done
"%~dp0weasel-config.exe" setup uninstall
set "result=%errorlevel%"
if not "%result%"=="0" goto done
call :removeStartup
set "result=%errorlevel%"
if not "%result%"=="0" goto done
if /i not "%resetUser%"=="yes" goto done
"%~dp0weasel-config.exe" user-dir reset
set "result=%errorlevel%"
goto done

:normal
setlocal DisableDelayedExpansion
"%~dp0weasel-config.exe" setup portable-uninstall %*
set "result=%errorlevel%"
if not "%result%"=="0" goto done
call :removeStartup
set "result=%errorlevel%"
if not "%result%"=="0" if "%language%"=="zh" (echo 无法移除登录自启动。) else echo Failed to remove automatic startup.
:done
if "%result%"=="0" (
  if "%language%"=="zh" (echo 卸载完成，用户数据已保留。) else echo Uninstallation complete. User data retained.
) else (
  if "%language%"=="zh" (echo 卸载失败，请检查上方的错误信息。按任意键退出。) else echo Uninstallation failed. Check the error above. Press any key to exit.
  pause >nul
)
goto finish

:help
"%~dp0weasel-config.exe" setup portable-uninstall %*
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
