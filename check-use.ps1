Add-Type -Namespace W -Name N -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern System.IntPtr FindWindowW(string c, System.IntPtr t); [DllImport("user32.dll")] public static extern bool PostMessageW(System.IntPtr h, uint m, System.IntPtr w, System.IntPtr l);'
[W.N]::SetProcessDPIAware() | Out-Null
$exe = Join-Path $PSScriptRoot 'target\release\island.exe'
function Read-Use($p, $label) {
    $p.Refresh(); $before = $p.TotalProcessorTime.TotalMilliseconds
    Start-Sleep -Seconds 5
    $p.Refresh(); $after = $p.TotalProcessorTime.TotalMilliseconds
    $c = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($p.Id)"
    "{0}: private {1:N1} MB, total {2:N1} MB, processor {3:N1}% of one core" -f $label, ($c.WorkingSetPrivate / 1MB), ($p.WorkingSet64 / 1MB), (($after - $before) / 50)
}
$p = Start-Process $exe -ArgumentList '--seconds', '60' -PassThru
Start-Sleep -Seconds 3
Read-Use $p 'resting'
Stop-Process -Id $p.Id -Confirm:$false; $p.WaitForExit()
$p = Start-Process $exe -ArgumentList '--open', '--seconds', '60' -PassThru
Start-Sleep -Seconds 3
Read-Use $p 'open, music playing'
[W.N]::PostMessageW([W.N]::FindWindowW('Island', [IntPtr]::Zero), 0x202, [IntPtr]::Zero, [IntPtr](180 * 65536 + 724)) | Out-Null
Start-Sleep -Seconds 1
Read-Use $p 'open, music paused'
Stop-Process -Id $p.Id -Confirm:$false
