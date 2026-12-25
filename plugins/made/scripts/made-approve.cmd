@echo off
rem Approve a human guard from your own terminal.
rem
rem   scripts\made-approve.cmd --ceremony ID --guard NAME --role ROLE
rem
rem Runs from cmd and PowerShell alike, whatever the script execution policy.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0made-terminal-command.ps1" approve-guard %*
exit /b %ERRORLEVEL%
