@echo off
rem Export one ceremony's journal as a signed evidence bundle.
rem
rem   scripts\made-export-evidence.cmd --ceremony ID --out FILE
rem
rem Runs from cmd and PowerShell alike, whatever the script execution policy.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0made-terminal-command.ps1" export-evidence %*
exit /b %ERRORLEVEL%
