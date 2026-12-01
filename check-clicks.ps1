# Presses every button of the open island (by posting messages to its window; the real
# mouse is not moved) and reads back what Windows says after each one.
# Needs a test player running: it will pause/skip whatever app is currently playing!
# The volume is put back to exactly what it was at the end.
Add-Type -Namespace W -Name N -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern System.IntPtr FindWindowW(string c, System.IntPtr t); [DllImport("user32.dll")] public static extern bool PostMessageW(System.IntPtr h, uint m, System.IntPtr w, System.IntPtr l);'
[W.N]::SetProcessDPIAware() | Out-Null
$exe = Join-Path $PSScriptRoot 'target\release\island.exe'
$log = Join-Path $PSScriptRoot 'shots\click.log'

function Read-State { $s = @{}; foreach ($line in ((& $exe --media-print | Out-String) -split "`r?`n")) { if ($line -match '^([^:]+): (.*)$') { $s[$matches[1]] = $matches[2] } }; $s }
function Show-State($label) { $s = Read-State; "{0,-22} title='{1}' playing={2} volume={3}" -f $label, $s['title'], $s['playing'], $s['volume'] }

$start = Read-State
if ($start['app'] -ne 'powershell.exe') { "Stopped: the current music app is '$($start['app'])', not the test player."; return }
if ($start['volume'] -notmatch 'Some\(([\d.]+)\) muted: false') { "Stopped: volume unreadable or muted: $($start['volume'])"; return }
$volume = [double]$matches[1]

$p = Start-Process $exe -ArgumentList '--open', '--seconds', '60' -PassThru -RedirectStandardOutput $log
Start-Sleep -Seconds 2
$h = [W.N]::FindWindowW('Island', [IntPtr]::Zero)
# x, y are in screen pixels at 200% scaling
function Click($x, $y) { [W.N]::PostMessageW($h, 0x202, [IntPtr]::Zero, [IntPtr]([int]$y * 65536 + [int]$x)) | Out-Null; Start-Sleep -Milliseconds 900 }
function Wheel($delta) { [W.N]::PostMessageW($h, 0x20A, [IntPtr]([long]$delta * 65536), [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 600 }
try {
    Show-State 'at the start'
    Click 724 180; Show-State 'after pause'
    Click 724 180; Show-State 'after play'
    Click 792 180; Show-State 'after next'
    Click 654 180; Show-State 'after previous'
    Click 44 628;  Show-State 'after speaker (mute)'
    Click 44 628;  Show-State 'after speaker again'
    Click 154 628; Show-State 'bar clicked middle-low'
    Wheel 120;     Show-State 'wheel up one notch'
    Wheel -120;    Show-State 'wheel down one notch'
    Click 352 628; Click 440 628; Click 528 628   # gaming, school, balanced
}
finally {
    (& $exe --set-volume $volume | Out-String) -split "`r?`n" | Where-Object { $_ -match '^volume' } | ForEach-Object { "restored $_" }
    Stop-Process -Id $p.Id -Confirm:$false -ErrorAction SilentlyContinue
    Get-Content $log
}
