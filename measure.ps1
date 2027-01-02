Add-Type -AssemblyName System.Windows.Forms, System.Drawing
(New-Object -ComObject Shell.Application).MinimizeAll()
New-Item -ItemType Directory -Force shots | Out-Null
$rows = @()
foreach ($round in 0..2) {
  foreach ($style in 'dark-hour', 'full-moon', 'phantom-thieves', 'joses-shop') {
    foreach ($which in 'before', 'after') {
      $dir = "$env:RUNNER_TEMP\m-$round-$style-$which"
      New-Item -ItemType Directory -Force "$dir\data", "$dir\downloads" | Out-Null
      $theme = @{ theme = $style; settings = @{} }
      @{ look_preset = @{ light = $theme; dark = $theme } } | ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8NoBOM "$dir\data\gui.json"
      @{ default_destination = "$dir\downloads" } | ConvertTo-Json | Set-Content -Encoding utf8NoBOM "$dir\data\settings.json"
      $env:PHANTOM_DATA_DIR = "$dir\data"; $env:PHANTOM_DOWNLOAD_DIR = "$dir\downloads"
      $env:RUNE_CPU_FIRST = '0'
      $app = Start-Process "out\$which\phantom-gui.exe" -PassThru -NoNewWindow -RedirectStandardError "$dir\err.log"
      $log = ''
      while (((Get-Date) - $app.StartTime).TotalSeconds -lt 120) {
        Start-Sleep -Milliseconds 200
        $log = Get-Content -Raw "$dir\err.log"
        $last = [regex]::Matches("$log", 'SEEN (\d+)').Count
        if ($last -gt 0 -and $last -eq [regex]::Matches("$log", 'READY (\d+)').Count) { break }
      }
      $start = ([DateTimeOffset]$app.StartTime).ToUnixTimeMilliseconds()
      Start-Sleep 2
      $app.Refresh()
      $cpu = [int]$app.TotalProcessorTime.TotalMilliseconds
      $times = [regex]::Matches((Get-Content -Raw "$dir\err.log"), '(VIEW|READY) (\d+)') | ForEach-Object { "$($_.Groups[1].Value.ToLower()) $([long]$_.Groups[2].Value - $start)" }
      [regex]::Matches((Get-Content -Raw "$dir\err.log"), '(OURS|RUNES) (\d+) (\d+) (\w+) (\d+)') | Where-Object { [int]$_.Groups[3].Value -gt 5 -or $_.Groups[1].Value -eq 'OURS' } | ForEach-Object { "   $($_.Groups[1].Value) $($_.Groups[4].Value) $($_.Groups[5].Value): $($_.Groups[3].Value) ms, done at $([long]$_.Groups[2].Value - $start)" }
      "$round $style $which`: $($times -join ', '); cpu $cpu"
      if ($round -eq 1) {
        $all = [System.Windows.Forms.SystemInformation]::VirtualScreen
        $p = New-Object System.Drawing.Bitmap $all.Width, $all.Height
        [System.Drawing.Graphics]::FromImage($p).CopyFromScreen($all.Location, [System.Drawing.Point]::Empty, $all.Size)
        $p.Save("$PWD\shots\$style-$which.png"); Copy-Item "$dir\err.log" "shots\$style-$which.log"
      }
      Stop-Process $app
      & "out\$which\phantom.exe" quit 2>&1 | Out-Null
      Get-Process phantom-service -ErrorAction SilentlyContinue | Stop-Process
    }
  }
}
exit 0