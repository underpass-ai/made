@echo off
rem Decide what the host may do, from your own terminal.
rem
rem   scripts\made-grant.cmd --profile core
rem
rem Runs from cmd and PowerShell alike, whatever the script execution policy.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0made-terminal-command.ps1" grant %*
exit /b %ERRORLEVEL%
