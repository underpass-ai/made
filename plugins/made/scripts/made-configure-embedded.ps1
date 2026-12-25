$ErrorActionPreference = "Stop"

$PluginRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$McpManifest = Join-Path $PluginRoot ".mcp.json"
$NativeLauncher = Join-Path $PluginRoot "scripts\run-embedded-mcp.cmd"
$Binary = if ($env:MADE_MCP_BIN) { $env:MADE_MCP_BIN } else { Join-Path $PluginRoot "bin\made-mcp.exe" }
if ($env:MADE_MCP_BIN -and -not (Test-Path -Path $Binary -PathType Leaf)) {
    throw "MADE setup: MADE_MCP_BIN is set to a missing executable."
}
if (-not (Test-Path -Path $Binary -PathType Leaf)) {
    $candidate = Get-Command made-mcp.exe -ErrorAction SilentlyContinue
    if ($candidate) { $Binary = $candidate.Source }
}
if (-not (Test-Path -Path $Binary -PathType Leaf)) {
    throw "MADE setup: no made-mcp.exe executable found; install the release binary first."
}

$Store = if ($env:MADE_MCP_STORE_PATH) {
    $env:MADE_MCP_STORE_PATH
} elseif ($env:LOCALAPPDATA) {
    Join-Path $env:LOCALAPPDATA "underpass-made\ceremonies.sqlite3"
} else {
    Join-Path $env:USERPROFILE ".local\state\underpass-made\ceremonies.sqlite3"
}
$StateRoot = Split-Path -Parent $Store
New-Item -ItemType Directory -Force -Path $StateRoot | Out-Null
$Legacy = Join-Path $StateRoot "ceremonies.redb"
if (-not (Test-Path $Store) -and (Test-Path $Legacy)) {
    throw "MADE setup: legacy Redb store found at $Legacy; convert it with made-mcp share-store before setup."
}

$ConfigRoot = if ($env:MADE_SETUP_CONFIG_ROOT) {
    $env:MADE_SETUP_CONFIG_ROOT
} elseif ($env:LOCALAPPDATA) {
    Join-Path $env:LOCALAPPDATA "underpass-made\embedded"
} else {
    Join-Path $env:USERPROFILE ".config\underpass-made\embedded"
}
New-Item -ItemType Directory -Force -Path $ConfigRoot | Out-Null
function Get-StoreDigest([string]$Path) {
    # cmd and PowerShell can spell the same Windows path with different slash
    # forms. Use one canonical spelling for the per-store config filename.
    $Canonical = [IO.Path]::GetFullPath($Path).Replace('/', '\')
    $HashInput = [Text.Encoding]::UTF8.GetBytes($Canonical)
    return (([Security.Cryptography.SHA256]::Create().ComputeHash($HashInput) | ForEach-Object { $_.ToString("x2") }) -join "")
}
$Hash = Get-StoreDigest $Store
$ConfigPath = Join-Path $ConfigRoot ($Hash.Substring(0, 16) + ".env")

function Get-ConfigValues([string]$Path) {
    if (-not (Test-Path -Path $Path -PathType Leaf)) { return @{} }
    $item = Get-Item -LiteralPath $Path -ErrorAction SilentlyContinue
    if (-not $item -or $item.LinkType) { throw "MADE setup: private setup configuration must be a regular file; repair it with made-setup." }
    try { $lines = Get-Content -LiteralPath $Path -ErrorAction Stop } catch {
        throw "MADE setup: private setup configuration is unreadable; repair it with made-setup."
    }
    $allowed = @(
        "MADE_AUTH_POLICY_ID",
        "MADE_AUTH_TRUSTED_HOST_ID",
        "MADE_CEREMONY_STORE_ID",
        "MADE_CEREMONY_SEARCH_CURSOR_HMAC_KEY"
    )
    $values = @{}
    foreach ($line in $lines) {
        if ([string]::IsNullOrWhiteSpace($line) -or $line.StartsWith("#")) { continue }
        if ($line -notmatch '^(MADE_[A-Z0-9_]+)=(.*)$' -or $allowed -notcontains $Matches[1] -or $values.ContainsKey($Matches[1])) {
            throw "MADE setup: private setup configuration is malformed; repair it with made-setup."
        }
        $values[$Matches[1]] = $Matches[2]
    }
    if ($values.Count -ne 4) { throw "MADE setup: private setup configuration is incomplete; repair it with made-setup." }
    return $values
}

function Get-Value([string]$Name, [hashtable]$Values) {
    $explicit = [Environment]::GetEnvironmentVariable($Name)
    if ($explicit) { return $explicit }
    if ($Values.ContainsKey($Name)) { return $Values[$Name] }
    return $null
}

function Assert-Identity([string]$Name, [string]$Value) {
    if ([string]::IsNullOrWhiteSpace($Value) -or $Value -match '[=\r\n\s]') { throw "MADE setup: $Name is empty or malformed." }
}

$Existing = Get-ConfigValues $ConfigPath
$Policy = Get-Value "MADE_AUTH_POLICY_ID" $Existing
$TrustedHost = Get-Value "MADE_AUTH_TRUSTED_HOST_ID" $Existing
$StoreId = Get-Value "MADE_CEREMONY_STORE_ID" $Existing
$Key = Get-Value "MADE_CEREMONY_SEARCH_CURSOR_HMAC_KEY" $Existing
$Digest = $Hash.Substring(0, 16)
if (-not $Policy) { $Policy = "made-local-policy-$Digest" }
if (-not $TrustedHost) { $TrustedHost = "made-local-host-$Digest" }
if (-not $StoreId) { $StoreId = "made-local-store-$Digest" }
if (-not $Key) {
    $bytes = New-Object byte[] 32
    $rng = [Security.Cryptography.RandomNumberGenerator]::Create()
    try { $rng.GetBytes($bytes) } finally { $rng.Dispose() }
    $Key = ($bytes | ForEach-Object { $_.ToString("x2") }) -join ""
}
Assert-Identity "MADE_AUTH_POLICY_ID" $Policy
Assert-Identity "MADE_AUTH_TRUSTED_HOST_ID" $TrustedHost
Assert-Identity "MADE_CEREMONY_STORE_ID" $StoreId
if ($Key -notmatch '^[0-9a-fA-F]{64}$') { throw "MADE setup: MADE_CEREMONY_SEARCH_CURSOR_HMAC_KEY must be 64 hexadecimal characters." }

if (-not (Test-Path -Path $ConfigPath -PathType Leaf)) {
    $Temporary = "$ConfigPath.tmp.$([guid]::NewGuid())"
    @(
        "# MADE embedded host configuration; managed by made-setup.",
        "MADE_AUTH_POLICY_ID=$Policy",
        "MADE_AUTH_TRUSTED_HOST_ID=$TrustedHost",
        "MADE_CEREMONY_STORE_ID=$StoreId",
        "MADE_CEREMONY_SEARCH_CURSOR_HMAC_KEY=$Key"
    ) | Set-Content -LiteralPath $Temporary -Encoding ascii
    Move-Item -LiteralPath $Temporary -Destination $ConfigPath
}

# Restrict the directory and file to the interactive owner plus SYSTEM. A
# failure is fatal: a leaked cursor key would invalidate the setup contract.
$user = if ($env:USERNAME) { $env:USERNAME } else { "$env:USERDOMAIN\$env:USERNAME" }
& icacls $ConfigRoot /inheritance:r /grant:r "${user}:(OI)(CI)F" /grant:r "*S-1-5-18:(OI)(CI)F" | Out-Null
& icacls $ConfigPath /inheritance:r /grant:r "${user}:F" /grant:r "*S-1-5-18:F" | Out-Null

$BootstrapOutput = & $Binary bootstrap-authorization $Store --policy-id $Policy --trusted-host-id $TrustedHost 2>&1
if ($LASTEXITCODE -ne 0) {
    throw "MADE setup: authorization bootstrap failed for the selected store; the private configuration was not replaced."
}

# One signing key per store, created once and never replaced by setup: an
# export is only evidence if the key that signed it stays the same key. The
# file inherits the owner+SYSTEM access list set on the directory above.
$EvidenceKey = Join-Path $ConfigRoot "$Digest.evidence-key"
if (-not (Test-Path -LiteralPath $EvidenceKey -PathType Leaf)) {
    & $Binary keygen $EvidenceKey | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "MADE setup: the evidence signing key could not be created at $EvidenceKey." }
}

# The package defaults to the POSIX launcher. Native setup owns this
# host-specific rewrite so both hosts keep the same single registration.
# Secrets stay in the owner-only per-store file and never enter the manifest.
$Registration = [ordered]@{
    mcpServers = [ordered]@{
        made = [ordered]@{
            command = "cmd.exe"
            args = @("/d", "/c", $NativeLauncher)
        }
    }
}
$ManifestJson = $Registration | ConvertTo-Json -Depth 4
$ManifestTemporary = "$McpManifest.tmp.$([guid]::NewGuid())"
$Utf8WithoutBom = New-Object System.Text.UTF8Encoding($false)
[IO.File]::WriteAllText($ManifestTemporary, $ManifestJson + [Environment]::NewLine, $Utf8WithoutBom)
Move-Item -LiteralPath $ManifestTemporary -Destination $McpManifest -Force

Write-Output "MADE setup: embedded store configured and authorization bootstrap completed."
Write-Output "MADE setup: persistent search cursor configured (key redacted)."
Write-Output "MADE setup: native launcher registered once for Codex and Claude."

$PublicKey = & $Binary public-key $EvidenceKey
if ($LASTEXITCODE -ne 0) { $PublicKey = "(unreadable; repair the key file)" }
Write-Output "MADE setup: evidence signing key at $EvidenceKey (owner-readable only)."
Write-Output "MADE setup: evidence public key $PublicKey; give it to whoever verifies your exports."

# Bootstrap grants nothing. What the host may do is the person's decision,
# taken at their terminal and never by the agent's session, so setup says what
# the host holds right now and how to change it rather than granting anything.
$CallerPolicy = $env:MADE_AUTH_POLICY_ID
$CallerHost = $env:MADE_AUTH_TRUSTED_HOST_ID
try {
    $env:MADE_AUTH_POLICY_ID = $Policy
    $env:MADE_AUTH_TRUSTED_HOST_ID = $TrustedHost
    $GrantState = @(& $Binary grant $Store --show)
    $GrantStatus = $LASTEXITCODE
} finally {
    $env:MADE_AUTH_POLICY_ID = $CallerPolicy
    $env:MADE_AUTH_TRUSTED_HOST_ID = $CallerHost
}
if ($GrantStatus -eq 0) {
    foreach ($line in $GrantState) {
        # The binary's own hint names the raw command; the plugin has a wrapper.
        if ($line -notlike "Grant the ordinary route with:*") { Write-Output "MADE setup: $line" }
    }
    if (($GrantState -join "`n") -like "*no business action*") {
        Write-Output "MADE setup: the host holds no grant yet; allow the ordinary route from your own terminal:"
        # Bare, the path runs from cmd and PowerShell; with a space in it, each
        # needs its own quoting, and this is PowerShell's.
        $GrantCommand = Join-Path $PSScriptRoot "made-grant.cmd"
        if ($GrantCommand -match '\s') { $GrantCommand = "& `"$GrantCommand`"" }
        Write-Output "MADE setup:   $GrantCommand --profile core"
    }
} else {
    Write-Output "MADE setup: could not read the host's grants; the store and policy were bootstrapped."
}
Write-Output "MADE setup: human approvals run from your terminal: scripts\made-approve.cmd --ceremony <id> --guard <name> --role <role>"
Write-Output "MADE setup: the MCP server lists the core tool profile; set MADE_MCP_TOOL_PROFILE=full in the host launch environment for every tool."
exit 0
