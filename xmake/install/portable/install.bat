@echo off
setlocal DisableDelayedExpansion
for %%A in ("%~1" "%~2" "%~3") do (
  if /i "%%~A"=="--help" goto help
  if /i "%%~A"=="-h" goto help
)
"%~dp0weasel-config.exe" setup portable-install %*
set "result=%errorlevel%"
if not "%result%"=="0" goto done
set "server=%~dp0WeaselServer.exe"
setlocal EnableDelayedExpansion
"%SystemRoot%\System32\reg.exe" add "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v WeaselPortableServer /t REG_SZ /d "\"!server!\"" /f >nul
set "result=%errorlevel%"
if not "%result%"=="0" echo Failed to register automatic startup.
:done
if not "%result%"=="0" pause
exit /b %result%

:help
"%~dp0weasel-config.exe" setup portable-install %*
exit /b %errorlevel%
