# ci.md N2: runs the given command with outbound traffic blocked by the firewall, except loopback,
# UDP port 47811 (nearby discovery) and the programs of the runner agent. Everything is undone
# afterwards, also when the command fails.
# Usage: netcut.ps1 <program> <arguments…>; no param block, so every argument reaches the program.
$ErrorActionPreference = 'Stop'
$group = 'holm-netcut'
$before = Get-NetFirewallProfile | Select-Object Name, Enabled, DefaultOutboundAction
try {
    New-NetFirewallRule -Group $group -DisplayName 'holm loopback v4' -Direction Outbound -RemoteAddress 127.0.0.0/8 -Action Allow | Out-Null
    New-NetFirewallRule -Group $group -DisplayName 'holm loopback v6' -Direction Outbound -RemoteAddress ::1 -Action Allow | Out-Null
    New-NetFirewallRule -Group $group -DisplayName 'holm nearby' -Direction Outbound -Protocol UDP -RemotePort 47811 -Action Allow | Out-Null
    $agents = Get-Process -Name 'Runner.Listener', 'Runner.Worker' -ErrorAction SilentlyContinue | ForEach-Object Path | Sort-Object -Unique
    if (-not $agents) { throw 'netcut: runner agent programs not found' }
    foreach ($p in $agents) {
        New-NetFirewallRule -Group $group -DisplayName "holm runner $p" -Direction Outbound -Program $p -Action Allow | Out-Null
    }
    Set-NetFirewallProfile -All -Enabled True -DefaultOutboundAction Block
    $exe, $rest = $args
    & $exe @rest
    $code = $LASTEXITCODE
} finally {
    foreach ($p in $before) { Set-NetFirewallProfile -Name $p.Name -Enabled $p.Enabled -DefaultOutboundAction $p.DefaultOutboundAction }
    Get-NetFirewallRule -Group $group -ErrorAction SilentlyContinue | Remove-NetFirewallRule
}
exit $code
