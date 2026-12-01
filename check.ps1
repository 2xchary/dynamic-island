# Checks the island without touching the real mouse:
#  1. photographs each preset over a stand-in dark wallpaper
#  2. runs the pretend-hover once and logs the open/close timing
#  3. reads memory and processor use resting, open, and after closing again
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type -Namespace W -Name S -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();'
[W.S]::SetProcessDPIAware() | Out-Null
Get-Process island -ErrorAction SilentlyContinue | Stop-Process -Confirm:$false
$exe = Join-Path $PSScriptRoot 'target\release\island.exe'
$shots = Join-Path $PSScriptRoot 'shots'
New-Item -ItemType Directory -Force $shots | Out-Null
$x = [int](([System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Width - 920) / 2)

$form = New-Object System.Windows.Forms.Form
$form.FormBorderStyle = 'None'
$form.StartPosition = 'Manual'
$form.ShowInTaskbar = $false
$form.TopMost = $true
$form.BackColor = [System.Drawing.Color]::FromArgb(22, 16, 44)
$form.Bounds = New-Object System.Drawing.Rectangle $x, 0, 920, 720
$form.Add_Paint({
    param($s, $e)
    foreach ($blob in @(@(160, 40, 300, 170, 60, 255), @(520, 300, 340, 40, 200, 255), @(380, 120, 150, 255, 194), @(60, 430, 260, 120, 70, 220))) {
        $color = if ($blob.Count -eq 5) { [System.Drawing.Color]::FromArgb($blob[3], $blob[4], 74) } else { [System.Drawing.Color]::FromArgb($blob[3], $blob[4], $blob[5]) }
        $b = New-Object System.Drawing.SolidBrush $color
        $e.Graphics.FillEllipse($b, $blob[0], $blob[1], $blob[2], $blob[2])
        $b.Dispose()
    }
})

function Wait-Painting($ms) {
    $end = (Get-Date).AddMilliseconds($ms)
    while ((Get-Date) -lt $end) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 20 }
}
function Read-Use($p, $label) {
    $p.Refresh(); $before = $p.TotalProcessorTime.TotalMilliseconds
    Wait-Painting 2000
    $p.Refresh(); $after = $p.TotalProcessorTime.TotalMilliseconds
    $c = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($p.Id)"
    "{0}: memory {1:N1} MB, processor {2:N1}% of one core" -f $label, ($c.WorkingSetPrivate / 1MB), (($after - $before) / 20)
}

$form.Show()
try {
    Wait-Painting 500
    foreach ($preset in 'balanced', 'school', 'gaming') {
        $p = Start-Process $exe -ArgumentList '--open', '--preset', $preset, '--seconds', '30' -PassThru
        Wait-Painting 2500
        $bmp = New-Object System.Drawing.Bitmap 920, 720
        $g = [System.Drawing.Graphics]::FromImage($bmp)
        $g.CopyFromScreen($x, 0, 0, 0, $bmp.Size)
        $bmp.Save((Join-Path $shots "$preset.png"))
        $g.Dispose(); $bmp.Dispose()
        if ($preset -eq 'balanced') { Read-Use $p 'open' }
        Stop-Process -Id $p.Id -Confirm:$false
        $p.WaitForExit()
    }
    $log = Join-Path $shots 'demo.log'
    $p = Start-Process $exe -ArgumentList '--demo', '--seconds', '12' -PassThru -RedirectStandardOutput $log
    Wait-Painting 7000
    Read-Use $p 'after closing again'
    $p.WaitForExit(10000) | Out-Null
    "quit by itself: " + $p.HasExited
    Get-Content $log
    $p = Start-Process $exe -ArgumentList '--seconds', '12' -PassThru
    Wait-Painting 4000
    Read-Use $p 'resting, never opened'
    Stop-Process -Id $p.Id -Confirm:$false -ErrorAction SilentlyContinue
}
finally { $form.Close() }

$out = New-Object System.Drawing.Bitmap 1420, 420
$g = [System.Drawing.Graphics]::FromImage($out)
$g.Clear([System.Drawing.Color]::FromArgb(24, 24, 28))
$g.InterpolationMode = 'HighQualityBicubic'
$font = New-Object System.Drawing.Font 'Segoe UI', 24, ([System.Drawing.GraphicsUnit]::Pixel)
$i = 0
foreach ($preset in 'Balanced', 'School', 'Gaming') {
    $g.DrawString($preset, $font, [System.Drawing.Brushes]::White, 10 + $i * 470, 6)
    $img = [System.Drawing.Image]::FromFile((Join-Path $shots "$($preset.ToLower()).png"))
    $g.DrawImage($img, (New-Object System.Drawing.Rectangle (10 + $i * 470), 46, 460, 360)); $img.Dispose()
    $i++
}
$out.Save((Join-Path $shots 'presets.png')); $g.Dispose(); $out.Dispose()
