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
"%~dp0weasel-config.exe" setup portable-uninstall %*
set "result=%errorlevel%"
if not "%result%"=="0" goto done
"%SystemRoot%\System32\reg.exe" query "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v WeaselPortableServer >nul 2>&1
if errorlevel 1 goto done
"%SystemRoot%\System32\reg.exe" delete "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v WeaselPortableServer /f >nul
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
