# For CI's Windows job: pictures of the real app on the runner's desktop, a folder of PNGs in `$out`: the main window in each style,
# Settings in Phantom's, and the snap layouts over maximize. Not a test: it waits fixed times, and nobody's failure is its.
param([string]$out = "$env:RUNNER_TEMP\screenshots")
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Native -Name User -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
[DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int w, int h, uint how);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out System.Drawing.Rectangle edges);
[DllImport("user32.dll")] public static extern void mouse_event(uint what, int dx, int dy, uint data, UIntPtr extra);
[DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint what, UIntPtr extra);
'@ -ReferencedAssemblies System.Drawing, System.Drawing.Primitives
[Native.User]::SetProcessDPIAware() | Out-Null
New-Item -ItemType Directory -Force $out | Out-Null
$bin = "$PWD\target\debug"
(New-Object -ComObject Shell.Application).MinimizeAll()

function Shoot($name) {
    $all = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $picture = New-Object System.Drawing.Bitmap $all.Width, $all.Height
    [System.Drawing.Graphics]::FromImage($picture).CopyFromScreen($all.Location, [System.Drawing.Point]::Empty, $all.Size)
    $picture.Save("$out\$name.png")
}

# How many colors are at 48 places of the window's empty middle: one where there's no scenery.
function Colors {
    $part = New-Object System.Drawing.Bitmap 800, 300
    [System.Drawing.Graphics]::FromImage($part).CopyFromScreen(100, 180, 0, 0, $part.Size)
    (0..47 | ForEach-Object { $part.GetPixel(($_ % 8) * 100, [math]::Floor($_ / 8) * 50).ToArgb() } | Sort-Object -Unique).Count
}

foreach ($look in @('phantom light', 'phantom dark', 'phantom-thieves dark', 'full-moon light', 'full-moon dark', 'dark-hour light', 'dark-hour dark', 'joses-shop dark', 'full-moon light gpu', 'dark-hour light gpu', 'joses-shop dark gpu')) {
    # The runner has no graphics card, so Rune draws on the processor, where no shader runs. `gpu` has it draw with Direct3D all
    # the same, in Windows' software adapter: the sceneries, as on a PC with a card, only slowly.
    $style, $half, $gpu = $look -split ' '
    $env:RUNE_CPU_FIRST = $gpu ? '0' : 'auto'
    $env:RUNE_GPU_LOG = '1'
    $name = $look -replace ' ', '-'
    $dir = "$env:RUNNER_TEMP\shots-$name"
    New-Item -ItemType Directory -Force "$dir\data", "$dir\downloads" | Out-Null
    # The half the runner's Appearance shows is the light one, unless told.
    $apps = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
    Set-ItemProperty $apps AppsUseLightTheme ([int]($half -eq 'light'))
    $theme = @{ theme = $style; settings = @{} }
    @{ look_preset = @{ light = $theme; dark = $theme } } | ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8NoBOM "$dir\data\gui.json"
    # With no default folder the first add would ask for one.
    @{ default_destination = "$dir\downloads" } | ConvertTo-Json | Set-Content -Encoding utf8NoBOM "$dir\data\settings.json"
    $env:PHANTOM_DATA_DIR = "$dir\data"
    $env:PHANTOM_DOWNLOAD_DIR = "$dir\downloads"
    $app = Start-Process "$bin\phantom-gui.exe" -PassThru -NoNewWindow -RedirectStandardError "$out\$name.log" -ArgumentList 'magnet:?xt=urn:btih:00000000000000000000000000000000000000aa&dn=Big+Buck+Bunny', 'magnet:?xt=urn:btih:00000000000000000000000000000000000000bb&dn=Sintel'
    Start-Sleep 14
    $app.Refresh()
    # Where it's whole on the runner's small screen; its size stays (SWP_NOSIZE, SWP_NOZORDER).
    [Native.User]::SetWindowPos($app.MainWindowHandle, 0, 20, 20, 0, 0, 5) | Out-Null
    [Native.User]::SetForegroundWindow($app.MainWindowHandle) | Out-Null
    Start-Sleep 1
    if ($gpu) {
        # The scenery comes once its shader is compiled.
        while ((Colors) -lt 4 -and ((Get-Date) - $app.StartTime).TotalSeconds -lt 240) { Start-Sleep 2 }
        $app.Refresh()
        "$(Colors) colors at $([int]((Get-Date) - $app.StartTime).TotalSeconds) s, $([int]$app.TotalProcessorTime.TotalSeconds) s of processor time" | Tee-Object "$out\$name.txt"
        Start-Sleep 2
    }
    Shoot $name
    if ($look -eq 'phantom light') {
        $edges = New-Object System.Drawing.Rectangle
        [Native.User]::GetWindowRect($app.MainWindowHandle, [ref]$edges) | Out-Null
        # A rectangle's Width is where Windows wrote the right edge. Maximize is the middle one of three buttons of 46.
        [System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point ($edges.Width - 75), ($edges.Y + 20)
        # A pointer that moves, as a person's does (MOUSEEVENTF_MOVE).
        1..10 | ForEach-Object { [Native.User]::mouse_event(1, 1 - 2 * ($_ % 2), 0, 0, 0); Start-Sleep -Milliseconds 100 }
        Start-Sleep 3
        Shoot 'snap-layouts'
        # Win+Z, which opens them from the keyboard; Escape closes them.
        foreach ($key in @(@(0x5B, 0), @(0x5A, 0), @(0x5A, 2), @(0x5B, 2))) { [Native.User]::keybd_event($key[0], 0, $key[1], 0) }
        Start-Sleep 3
        Shoot 'snap-layouts-by-key'
        [System.Windows.Forms.SendKeys]::SendWait('{ESC}')
        [System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point ($edges.X + 300), ($edges.Y + 300)
        Start-Sleep 1
        [System.Windows.Forms.SendKeys]::SendWait('^,')
        Start-Sleep 4
        Shoot 'settings'
    }
    Stop-Process $app
    & "$bin\phantom.exe" quit 2>&1 | Out-Null
    Get-Process phantom-service -ErrorAction SilentlyContinue | Stop-Process
}
exit 0
