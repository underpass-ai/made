$ErrorActionPreference = "Stop"

$Root = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$Plugin = Join-Path $Root "plugins\made"
$SourceBinary = Join-Path $Plugin "bin\made-mcp.exe"
if (-not (Test-Path $SourceBinary)) {
    throw "MADE Windows bootstrap: build the plugin binary before this test"
}

$Scratch = Join-Path (Join-Path $Root "tmp") ("made-bootstrap-" + [guid]::NewGuid())
$TestPlugin = Join-Path $Scratch "made"
New-Item -ItemType Directory -Path $Scratch | Out-Null
Copy-Item -Recurse $Plugin $TestPlugin
Remove-Item -Recurse -Force (Join-Path $TestPlugin "bin")

$global:MadeBootstrapRequests = @()
$global:MadeBootstrapSourceBinary = $SourceBinary
function global:Invoke-WebRequest {
    param(
        [switch]$UseBasicParsing,
        [Parameter(Mandatory = $true)][string]$Uri,
        [Parameter(Mandatory = $true)][string]$OutFile
    )
    $global:MadeBootstrapRequests += $Uri
    if ($Uri.EndsWith(".sha256")) {
        if ($env:MADE_FAKE_CURL_BAD_CHECKSUM -eq "1") {
            ("0" * 64) + "  made-mcp.exe" | Set-Content -NoNewline $OutFile
        }
        else {
            $Digest = (Get-FileHash -Algorithm SHA256 $global:MadeBootstrapSourceBinary).Hash.ToLowerInvariant()
            "$Digest  made-mcp.exe" | Set-Content -NoNewline $OutFile
        }
    }
    else {
        Copy-Item $global:MadeBootstrapSourceBinary $OutFile
    }
}

try {
    $Manifest = Get-Content -Raw (Join-Path $Plugin ".codex-plugin\plugin.json") | ConvertFrom-Json
    $Version = ($Manifest.version -split '\+')[0]
    $InstallDir = Join-Path $TestPlugin "bin"
    $env:MADE_INSTALL_DIR = $InstallDir

    & (Join-Path $TestPlugin "scripts\made-install-binary.ps1")
    if ($LASTEXITCODE -ne 0) {
        throw "MADE Windows bootstrap: setup adapter failed"
    }

    $Asset = "made-mcp-v$Version-x86_64-pc-windows-msvc.exe"
    $Expected = "https://github.com/underpass-ai/made/releases/download/v$Version/$Asset"
    if (($global:MadeBootstrapRequests.Count -ne 2) -or
        ($global:MadeBootstrapRequests[0] -ne $Expected) -or
        ($global:MadeBootstrapRequests[1] -ne "$Expected.sha256")) {
        throw "MADE Windows bootstrap: setup requested the wrong release assets"
    }

    $Installed = Join-Path $InstallDir "made-mcp.exe"
    $InstalledVersion = (& $Installed --version 2>$null) -replace '^made-mcp ([^ ]+).*$', '$1'
    if ($InstalledVersion -ne $Version) {
        throw "MADE Windows bootstrap: installed version $InstalledVersion, expected $Version"
    }

    # Setup owns the generated cursor key and private host configuration.
    $env:MADE_MCP_STORE_PATH = Join-Path $Scratch "ceremonies.sqlite3"
    $env:MADE_SETUP_CONFIG_ROOT = Join-Path $Scratch "host-config"
    Remove-Item Env:MADE_AUTH_POLICY_ID -ErrorAction SilentlyContinue
    Remove-Item Env:MADE_AUTH_TRUSTED_HOST_ID -ErrorAction SilentlyContinue
    Remove-Item Env:MADE_CEREMONY_STORE_ID -ErrorAction SilentlyContinue
    Remove-Item Env:MADE_CEREMONY_SEARCH_CURSOR_HMAC_KEY -ErrorAction SilentlyContinue
    $env:MADE_MCP_BIN = $Installed
    & (Join-Path $TestPlugin "scripts\made-configure-embedded.ps1") | Out-Null
    if ($LASTEXITCODE -ne 0) {
        throw "MADE Windows bootstrap: embedded setup failed"
    }
    $ConfigFile = Get-ChildItem -Path $env:MADE_SETUP_CONFIG_ROOT -Filter *.env -Recurse | Select-Object -First 1
    if (-not $ConfigFile) { throw "MADE Windows bootstrap: setup did not persist private host configuration" }
    $ReaderOutput = & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $TestPlugin "scripts\read-embedded-config.ps1") -StorePath $env:MADE_MCP_STORE_PATH -ConfigRoot $env:MADE_SETUP_CONFIG_ROOT 2>&1
    if ($LASTEXITCODE -ne 0) {
        $ConfigNames = (Get-ChildItem -Path $env:MADE_SETUP_CONFIG_ROOT -Filter *.env -Recurse | ForEach-Object Name) -join ","
        throw "MADE Windows bootstrap: config reader exit $LASTEXITCODE for store '$env:MADE_MCP_STORE_PATH' and root '$env:MADE_SETUP_CONFIG_ROOT'; files: $ConfigNames"
    }
    if (-not (Get-Acl -LiteralPath $ConfigFile.FullName).AreAccessRulesProtected) {
        throw "MADE Windows bootstrap: private host configuration still inherits permissions"
    }
    $ManifestPath = Join-Path $TestPlugin ".mcp.json"
    $Registration = (Get-Content -Raw -LiteralPath $ManifestPath | ConvertFrom-Json).mcpServers.made
    $ExpectedLauncher = Join-Path $TestPlugin "scripts\run-embedded-mcp.cmd"
    if ($Registration.command -ne "cmd.exe" -or
        $Registration.args.Count -ne 3 -or
        $Registration.args[0] -ne "/d" -or
        $Registration.args[1] -ne "/c" -or
        $Registration.args[2] -ne $ExpectedLauncher) {
        throw "MADE Windows bootstrap: setup did not replace the single registration with the native launcher"
    }
    if ((Get-Content -Raw -LiteralPath $ManifestPath) -match "MADE_CEREMONY_SEARCH_CURSOR_HMAC_KEY") {
        throw "MADE Windows bootstrap: registration leaked private configuration"
    }
    $ConfigBeforeRestart = Get-Content -Raw -LiteralPath $ConfigFile.FullName
    & (Join-Path $TestPlugin "scripts\made-configure-embedded.ps1") | Out-Null
    if ($LASTEXITCODE -ne 0 -or
        (Get-Content -Raw -LiteralPath $ConfigFile.FullName) -ne $ConfigBeforeRestart) {
        throw "MADE Windows bootstrap: repeated setup changed private store identity or cursor configuration"
    }
    $RestartedServers = (Get-Content -Raw -LiteralPath $ManifestPath | ConvertFrom-Json).mcpServers
    if (@($RestartedServers.PSObject.Properties).Count -ne 1 -or -not $RestartedServers.made) {
        throw "MADE Windows bootstrap: repeated setup created duplicate registrations"
    }
    $Initialize = '{"jsonrpc":"2.0","id":1,"method":"initialize"}'
    $RegistrationArgs = @($Registration.args)
    $Response = $Initialize | & $Registration.command @RegistrationArgs
    if (($LASTEXITCODE -ne 0) -or -not (($Response | ConvertFrom-Json).result.serverInfo)) {
        throw "MADE Windows bootstrap: verified binary did not start through the registered native launcher"
    }

    # The terminal commands a person runs: what setup left behind is enough to
    # read the grants and reach the store, and neither a grant nor an approval
    # is taken from a pipe.
    if (-not (Get-ChildItem -Path $env:MADE_SETUP_CONFIG_ROOT -Filter *.evidence-key | Select-Object -First 1)) {
        throw "MADE Windows bootstrap: setup did not create the evidence signing key"
    }
    $GrantCommand = Join-Path $TestPlugin "scripts\made-grant.cmd"
    $ApproveCommand = Join-Path $TestPlugin "scripts\made-approve.cmd"
    $ExportCommand = Join-Path $TestPlugin "scripts\made-export-evidence.cmd"
    $Shown = (& $GrantCommand --show) -join "`n"
    if ($LASTEXITCODE -ne 0 -or $Shown -notlike "*No grant names this principal*") {
        throw "MADE Windows bootstrap: made-grant.cmd --show did not read the host's grants (exit $LASTEXITCODE): $Shown"
    }
    # Stop turns a native command's redirected stderr into a terminating error.
    $ErrorActionPreference = "Continue"
    $Refused = ("yes" | & $GrantCommand --profile core 2>&1 | Out-String)
    $RefusedExit = $LASTEXITCODE
    $NotApproved = ("yes" | & $ApproveCommand --ceremony none --guard none --role none --reason "two words" 2>&1 | Out-String)
    $NotApprovedExit = $LASTEXITCODE
    $ExportPath = Join-Path $Scratch "none.evidence.json"
    $NotExported = (& $ExportCommand --ceremony none --out $ExportPath 2>&1 | Out-String)
    $NotExportedExit = $LASTEXITCODE
    $ErrorActionPreference = "Stop"
    if ($RefusedExit -ne 2 -or $Refused -notlike "*interactive terminal*") {
        throw "MADE Windows bootstrap: made-grant.cmd accepted piped input (exit $RefusedExit): $Refused"
    }
    if ($NotApprovedExit -ne 2 -or $NotApproved -notlike "*interactive terminal*") {
        throw "MADE Windows bootstrap: made-approve.cmd accepted piped input (exit $NotApprovedExit): $NotApproved"
    }
    if ($NotExportedExit -ne 1 -or $NotExported -notlike "*could not export ceremony*") {
        throw "MADE Windows bootstrap: made-export-evidence.cmd did not reach the engine (exit $NotExportedExit): $NotExported"
    }

    $global:MadeBootstrapRequests = @()
    $env:MADE_SETUP_FORCE = "1"
    $env:MADE_FAKE_CURL_BAD_CHECKSUM = "1"
    $env:MADE_INSTALL_DIR = Join-Path $Scratch "bad-bin"
    $Rejected = $false
    try {
        & (Join-Path $TestPlugin "scripts\made-install-binary.ps1") | Out-Null
    }
    catch {
        $Rejected = $_.Exception.Message -like "*checksum mismatch*"
    }
    if (-not $Rejected) {
        throw "MADE Windows bootstrap: accepted a mismatched checksum"
    }
    if (Test-Path (Join-Path $env:MADE_INSTALL_DIR "made-mcp.exe")) {
        throw "MADE Windows bootstrap: installed a binary after checksum failure"
    }

    Write-Output "MADE native Windows marketplace bootstrap passed"
}
finally {
    Remove-Item Env:MADE_INSTALL_DIR -ErrorAction SilentlyContinue
    Remove-Item Env:MADE_SETUP_FORCE -ErrorAction SilentlyContinue
    Remove-Item Env:MADE_FAKE_CURL_BAD_CHECKSUM -ErrorAction SilentlyContinue
    Remove-Item Env:MADE_MCP_STORE_PATH -ErrorAction SilentlyContinue
    Remove-Item Env:MADE_SETUP_CONFIG_ROOT -ErrorAction SilentlyContinue
    Remove-Item Env:MADE_MCP_BIN -ErrorAction SilentlyContinue
    Remove-Item Env:MADE_AUTH_POLICY_ID -ErrorAction SilentlyContinue
    Remove-Item Env:MADE_AUTH_TRUSTED_HOST_ID -ErrorAction SilentlyContinue
    Remove-Item Env:MADE_CEREMONY_STORE_ID -ErrorAction SilentlyContinue
    Remove-Item Env:MADE_CEREMONY_SEARCH_CURSOR_HMAC_KEY -ErrorAction SilentlyContinue
    Remove-Item Function:\global:Invoke-WebRequest -ErrorAction SilentlyContinue
    Remove-Variable MadeBootstrapRequests -Scope Global -ErrorAction SilentlyContinue
    Remove-Variable MadeBootstrapSourceBinary -Scope Global -ErrorAction SilentlyContinue
    Remove-Item -Recurse -Force $Scratch -ErrorAction SilentlyContinue
}

# The refused export above left its exit code behind, and the runner reports
# the last native one as the step result. Every failure here throws instead.
exit 0
