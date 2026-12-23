@echo off
setlocal DisableDelayedExpansion
for %%A in ("%~1" "%~2" "%~3") do (
  if /i "%%~A"=="--help" goto help
  if /i "%%~A"=="-h" goto help
)
"%~dp0weasel-config.exe" setup portable-uninstall %*
set "result=%errorlevel%"
if not "%result%"=="0" goto done
"%SystemRoot%\System32\reg.exe" query "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v WeaselPortableServer >nul 2>&1
if errorlevel 1 goto done
"%SystemRoot%\System32\reg.exe" delete "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v WeaselPortableServer /f >nul
set "result=%errorlevel%"
if not "%result%"=="0" echo Failed to remove automatic startup.
:done
if not "%result%"=="0" pause
exit /b %result%

:help
"%~dp0weasel-config.exe" setup portable-uninstall %*
exit /b %errorlevel%
