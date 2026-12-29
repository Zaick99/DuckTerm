# Separate loopback daemon. Only the unknown-host refusal is tested, never login.
$ErrorActionPreference = 'Stop'
$cap = Get-WindowsCapability -Online -Name OpenSSH.Server~~~~0.0.1.0
if ($cap.State -ne 'Installed') { Add-WindowsCapability -Online -Name $cap.Name | Out-Null }
$ssh = "$env:SystemRoot\System32\OpenSSH"
$dir = Join-Path $env:RUNNER_TEMP (New-Guid).ToString()
New-Item -ItemType Directory $dir | Out-Null
$proc = $null
try {
    & "$ssh\ssh-keygen.exe" -q -t ed25519 -N '' -f "$dir\host"
    if ($LASTEXITCODE) { throw 'host key generation failed' }
    $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $env:DUCKTERM_TEST_PORT = $listener.LocalEndpoint.Port
    $listener.Stop()
    @(
        'ListenAddress 127.0.0.1', "Port $env:DUCKTERM_TEST_PORT", 'PidFile none',
        ('HostKey "' + $dir.Replace('\','/') + '/host"'), 'DenyUsers *',
        'PasswordAuthentication no', 'PubkeyAuthentication no'
    ) | Set-Content -Encoding ascii "$dir\config"
    $proc = Start-Process "$ssh\sshd.exe" -ArgumentList "-D -e -f `"$dir\config`"" -PassThru
    Start-Sleep 2
    if ($proc.HasExited) { throw 'Windows SSH test host failed to start' }
    # Cargo does not discover nested tests/common/mod.rs as an integration crate.
    Copy-Item tests/common/mod.rs tests/quality_host.rs -ErrorAction Stop
    cargo test --locked --test quality_host refusing_unknown_host_ends_handshake -- --show-output --format pretty | Tee-Object -FilePath "$dir\result"
    if ($LASTEXITCODE) { throw 'Windows handshake failed' }
    Get-Content "$dir\result" | python scripts/quality.py report
    if ($LASTEXITCODE) { throw 'No Windows handshake coverage' }
} finally {
    if ($proc -and !$proc.HasExited) { $proc.Kill(); $proc.WaitForExit() }
    Remove-Item -Recurse -Force $dir
}
