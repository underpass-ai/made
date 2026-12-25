# The native Windows half of made-grant, made-approve and made-export-evidence.
#
# Each .cmd names the made-mcp command to run. This finds the same binary,
# store and private setup configuration the launcher uses, then hands over to
# made-mcp, which shows what is about to be recorded and asks. No param block
# on purpose: PowerShell would try to bind the command's own --flags.
#
# Exit codes are made-mcp's: 0 recorded or shown, 3 declined, 2 usage or not a
# terminal, 1 the store, the policy or the engine refused. 127: no executable.
$ErrorActionPreference = "Stop"

function Stop-Command([int]$Code, [string[]]$Lines) {
    foreach ($line in $Lines) { [Console]::Error.WriteLine("MADE plugin: $line") }
    exit $Code
}

$Command = $args[0]
# Sliced, not Select-Object: under Windows PowerShell started from PowerShell 7
# the inherited module path can keep that cmdlet's module from loading.
$Forwarded = @()
if ($args.Count -gt 1) { $Forwarded = @($args[1..($args.Count - 1)]) }
$Wrappers = @{
    "grant"           = "made-grant.cmd"
    "approve-guard"   = "made-approve.cmd"
    "export-evidence" = "made-export-evidence.cmd"
}
if (-not $Command -or -not $Wrappers.ContainsKey($Command)) {
    Stop-Command 2 @("run made-grant.cmd, made-approve.cmd or made-export-evidence.cmd instead of this file.")
}
$Wrapper = $Wrappers[$Command]

$PluginRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$Binary = if ($env:MADE_MCP_BIN) { $env:MADE_MCP_BIN } else { Join-Path $PluginRoot "bin\made-mcp.exe" }
if ($env:MADE_MCP_BIN -and -not (Test-Path -LiteralPath $Binary -PathType Leaf)) {
    Stop-Command 127 @("MADE_MCP_BIN is set to a missing executable.")
}
if (-not (Test-Path -LiteralPath $Binary -PathType Leaf)) {
    $candidate = Get-Command made-mcp.exe -ErrorAction SilentlyContinue
    if ($candidate) { $Binary = $candidate.Source }
}
if (-not (Test-Path -LiteralPath $Binary -PathType Leaf)) {
    Stop-Command 127 @("no made-mcp.exe executable found; run /made:setup in Claude Code or the made-setup skill in Codex.")
}

# The same defaults as run-embedded-mcp.cmd and made-configure-embedded.ps1.
$StateRoot = if ($env:LOCALAPPDATA) { $env:LOCALAPPDATA } else { Join-Path $env:USERPROFILE ".local\state" }
$Store = if ($env:MADE_MCP_STORE_PATH) { $env:MADE_MCP_STORE_PATH } else { Join-Path $StateRoot "underpass-made\ceremonies.sqlite3" }
$ConfigRoot = if ($env:MADE_SETUP_CONFIG_ROOT) {
    $env:MADE_SETUP_CONFIG_ROOT
} elseif ($env:LOCALAPPDATA) {
    Join-Path $env:LOCALAPPDATA "underpass-made\embedded"
} else {
    Join-Path $env:USERPROFILE ".config\underpass-made\embedded"
}
if (-not (Test-Path -LiteralPath $Store -PathType Leaf)) {
    Stop-Command 2 @("no store at $Store; run made-setup (or /made:setup) first.")
}

if ($Command -eq "export-evidence") {
    $Key = $env:MADE_EVIDENCE_SIGNING_KEY_PATH
    if (-not $Key) {
        $Canonical = [IO.Path]::GetFullPath($Store).Replace('/', '\')
        $Hash = ([Security.Cryptography.SHA256]::Create().ComputeHash([Text.Encoding]::UTF8.GetBytes($Canonical)) | ForEach-Object { $_.ToString("x2") }) -join ""
        $Key = Join-Path $ConfigRoot ($Hash.Substring(0, 16) + ".evidence-key")
    }
    if (-not (Test-Path -LiteralPath $Key -PathType Leaf)) {
        Stop-Command 2 @(
            "no evidence signing key at $Key.",
            "run made-setup (or /made:setup) to create one for this store, or set MADE_EVIDENCE_SIGNING_KEY_PATH."
        )
    }
    & $Binary export-evidence $Store --key $Key @Forwarded
    exit $LASTEXITCODE
}

# read-embedded-config.ps1 prints only what the environment does not already
# say, and exits, so it runs in a child process. Of its values the terminal
# commands need two; the cursor key is dropped here and never exported.
$Shell = (Get-Process -Id $PID).Path
$Lines = & $Shell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot "read-embedded-config.ps1") -StorePath $Store -ConfigRoot $ConfigRoot
if ($LASTEXITCODE -eq 2) {
    Stop-Command 2 @("private setup configuration is unreadable or malformed; repair it with made-setup (or /made:setup).")
}
foreach ($line in $Lines) {
    $name, $value = $line -split '=', 2
    if ($name -in @("MADE_AUTH_POLICY_ID", "MADE_AUTH_TRUSTED_HOST_ID")) {
        [Environment]::SetEnvironmentVariable($name, $value)
    }
}
if (-not $env:MADE_AUTH_POLICY_ID -or -not $env:MADE_AUTH_TRUSTED_HOST_ID) {
    Stop-Command 2 @("embedded authorization configuration is missing; run made-setup (or /made:setup) for the selected store.")
}

$ReadOnly = ($Command -eq "grant") -and ($Forwarded -contains "--show")
if (-not $ReadOnly -and ([Console]::IsInputRedirected -or [Console]::IsOutputRedirected)) {
    Stop-Command 2 @("$Wrapper must be run by a person at an interactive terminal; it does not take answers from a pipe.")
}

& $Binary $Command $Store @Forwarded
exit $LASTEXITCODE
