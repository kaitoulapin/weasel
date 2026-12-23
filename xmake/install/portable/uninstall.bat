@echo off
setlocal DisableDelayedExpansion
"%~dp0weasel-config.exe" setup portable-uninstall %*
set "result=%errorlevel%"
if not "%result%"=="0" pause
exit /b %result%
