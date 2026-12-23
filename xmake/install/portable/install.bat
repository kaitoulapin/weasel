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
