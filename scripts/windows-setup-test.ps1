# Usage: scripts/windows-setup-test.ps1 SETUP.EXE
#
# Installs Phantom with its real setup, silently, updates it, and removes it, and looks at what each leaves. Only for a machine
# that's thrown away after (GitHub's runner): it writes to this user's registry and PATH, and wants no Phantom installed.
# PHANTOM_DATA_DIR and PHANTOM_DOWNLOAD_DIR name the folders it uses.
param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = 'Stop'
foreach ($name in 'PHANTOM_DATA_DIR', 'PHANTOM_DOWNLOAD_DIR') {
    $folder = [Environment]::GetEnvironmentVariable($name)
    if (-not $folder) { throw "$name isn't set" }
    New-Item -ItemType Directory -Force $folder | Out-Null
}
Add-Type -Namespace Native -Name Api -MemberDefinition @'
[DllImport("ntdll.dll")] public static extern int NtSuspendProcess(IntPtr process);
[DllImport("ntdll.dll")] public static extern int NtResumeProcess(IntPtr process);
[DllImport("shell32.dll")] public static extern void SHChangeNotify(int what, uint flags, IntPtr a, IntPtr b);
[DllImport("shlwapi.dll", CharSet = CharSet.Unicode)]
public static extern int AssocQueryString(int flags, int what, string of, string verb, System.Text.StringBuilder told, ref uint length);
'@

$app = "$env:LOCALAPPDATA\Programs\Phantom"
$menu = "$([Environment]::GetFolderPath('Programs'))\Phantom.lnk"
$programs = 'phantom-gui.exe', 'phantom-service.exe', 'phantom.exe'
$logs = New-Item -ItemType Directory -Force "$env:RUNNER_TEMP\setup-logs"
$ours = 'Software\Classes\Phantom.Magnet', 'Software\Classes\Phantom.Torrent', 'Software\Phantom',
    'Software\Microsoft\Windows\CurrentVersion\Uninstall\io.github.hugeletters.phantom_is1'

function Check($what, $so) { if (-not $so) { throw "FAILED: $what" }; "  ok: $what" }

# Runs setup or its uninstaller, and returns its exit code.
function Run($name, $program, $more = @()) {
    $started = Get-Date
    $ran = Start-Process $program -PassThru -Wait -ArgumentList (@('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/LOG=`"$logs\$name.txt`"") + $more)
    Write-Host "$name`: exit code $($ran.ExitCode) in $([int]((Get-Date) - $started).TotalSeconds) s"
    $ran.ExitCode
}

# The user's PATH as it's written, with its kind; nothing if there's none.
function PathNow {
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment')
    if ($key.GetValueNames() -contains 'Path') { $key.GetValue('Path', $null, 'DoNotExpandEnvironmentNames'), $key.GetValueKind('Path') -join '|' }
}
function SetPath($path, $kind = 'ExpandString') {
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
    if ($path) { $key.SetValue('Path', $path, $kind) } else { $key.DeleteValue('Path', $false) }
}

function Exported($key) { (reg export "HKCU\$key" "$logs\key.reg" /y | Out-Null); Get-Content -Raw "$logs\key.reg" }
# What Windows opens it with: ASSOCSTR_COMMAND.
function Opens($what) {
    [Native.Api]::SHChangeNotify(0x8000000, 0, 0, 0)
    $length = [uint32]1000
    $told = New-Object System.Text.StringBuilder 1000
    if ([Native.Api]::AssocQueryString(0, 1, $what, 'open', $told, [ref]$length) -eq 0) { "$told" }
}

function Running { @(Get-Process phantom-gui, phantom-service, phantom -ErrorAction SilentlyContinue) }
# A byte more at the end of each, which setup's own doesn't have: shows whether it was replaced.
function Mark { foreach ($file in $programs) { [IO.File]::AppendAllText("$app\$file", 'x') } }
function Hashes { foreach ($file in $programs) { (Get-FileHash "$app\$file").Hash } }
# The app, its service, and nothing else of Phantom's.
function BothRun {
    for ($i = 0; "$((Running).Name | Sort-Object)" -ne 'phantom-gui phantom-service' -and $i -lt 300; $i++) { Start-Sleep -Milliseconds 100 }
    Check "the app and the service run ($((Running).Name))" ($i -lt 300)
}
function Same($a, $b) { ($a -join ' ') -eq ($b -join ' ') }

Check 'no Phantom is installed or runs here' (-not (Test-Path $app) -and -not (Running))
# A torrent that's downloaded already.
$film = [Text.Encoding]::ASCII.GetBytes('a film')
[IO.File]::WriteAllBytes("$env:PHANTOM_DOWNLOAD_DIR\film.mkv", $film)
$torrent = "$env:RUNNER_TEMP\film.torrent"
[IO.File]::WriteAllBytes($torrent, [Text.Encoding]::ASCII.GetBytes('d4:infod6:lengthi6e4:name8:film.mkv12:piece lengthi16384e6:pieces20:') +
    [Security.Cryptography.SHA1]::HashData($film) + [Text.Encoding]::ASCII.GetBytes('ee'))

# Another client, which has both as the default.
$classes = 'HKCU:\Software\Classes'
foreach ($key in 'magnet', 'Other.Torrent') {
    New-Item -Force "$classes\$key\shell\open\command" -Value '"C:\Windows\System32\notepad.exe" "%1"' | Out-Null
}
Set-ItemProperty "$classes\magnet" 'URL Protocol' ''
New-Item -Force "$classes\.torrent\OpenWithProgids" | Out-Null
Set-Item "$classes\.torrent" 'Other.Torrent'
Set-ItemProperty "$classes\.torrent\OpenWithProgids" 'Other.Torrent' ''
$theirs = (Exported 'Software\Classes\magnet'), (Exported 'Software\Classes\.torrent')
$opens = (Opens 'magnet'), (Opens '.torrent')
Check 'the other client opens both' ($opens[0] -like '*notepad*' -and $opens[1] -like '*notepad*')

# A long PATH, with a variable in it, letters beyond ASCII, and a folder whose name begins as Phantom's does.
$entries = @('%USERPROFILE%\bin', "$app Beta", 'C:\Фильмы\bin') + (1..120 | ForEach-Object { "C:\Tools\a folder with a rather long name\$_" })
$long = $entries -join ';'
SetPath $long
$path = PathNow

"`nA clean install"
Check 'exit code 0' ((Run 'install' $Setup) -eq 0)
foreach ($file in $programs + 'LICENSE.txt', 'THIRD-PARTY-NOTICES.txt', 'icons\app-icons.json') { Check "$file is there" ((Get-Item "$app\$file").Length -gt 0) }
Check 'the Start menu opens it' ((New-Object -ComObject WScript.Shell).CreateShortcut($menu).TargetPath -eq "$app\phantom-gui.exe")
Check 'the PATH has it at its end, the rest as it was' ((PathNow) -ceq "$long;$app|ExpandString")
Check 'the other client still opens magnet links' ((Opens 'magnet') -eq $opens[0])
# Windows asks the person at the next double click, and lists both.
Check "Phantom doesn't open .torrent files ($(Opens '.torrent'))" ((Opens '.torrent') -notlike '*phantom*')
Check 'the magnet link is the other client''s' ((Exported 'Software\Classes\magnet') -ceq $theirs[0])
Check 'the default for .torrent is the other client' ((Get-Item "$classes\.torrent").GetValue('') -eq 'Other.Torrent')
Check 'Phantom is among the apps for .torrent' ((Get-Item "$classes\.torrent\OpenWithProgids").Property -contains 'Phantom.Torrent')
$capabilities = "HKCU:\$((Get-ItemProperty 'HKCU:\Software\RegisteredApplications').Phantom)"
Check "Windows' Settings offer it for .torrent" ((Get-Item "$capabilities\FileAssociations").GetValue('.torrent') -eq 'Phantom.Torrent')
Check 'Installed apps names the publisher' ((Get-ItemProperty "HKCU:\$($ours[-1])").Publisher -eq 'HugeLetters')
$released = Hashes

"`nA second setup while one runs"
Mark
$marked = Hashes
# The mutex a running setup holds.
$other = New-Object System.Threading.Mutex($false, 'PhantomSetup')
try { Check 'an exit code that says so' ((Run 'second' $Setup) -ne 0) } finally { $other.Dispose() }
Check 'nothing is replaced' (Same $marked (Hashes))
Check 'it says whose setup is running' ((Get-Content -Raw "$logs\second.txt") -match "Phantom's setup is already running")

"`nAn update over the app and its service"
Mark
Start-Process "$app\phantom-gui.exe"
& "$app\phantom.exe" add $torrent --destination $env:PHANTOM_DOWNLOAD_DIR
BothRun
$log = "$env:PHANTOM_DATA_DIR\service.log"
# As a person has it: without what lets Phantom's own tests run it there.
$env:PHANTOM_UNFINISHED_WINDOWS = $null
Check 'exit code 0' ((Run 'update' $Setup) -eq 0)
$env:PHANTOM_UNFINISHED_WINDOWS = 1
Check 'nothing runs' (-not (Running))
Check 'the programs are replaced' (Same $released (Hashes))
Check 'the service finished its stop' ((Get-Content -Raw $log) -match 'stopped')
Check 'the PATH has it once' ((PathNow) -ceq "$long;$app|ExpandString")

"`nA phantom.exe that can't start"
$cli = "$env:RUNNER_TEMP\phantom.exe"
Copy-Item "$app\phantom.exe" $cli
Start-Process "$app\phantom-gui.exe"
BothRun
foreach ($how in 'damaged', 'missing') {
    if ($how -eq 'damaged') { [IO.File]::WriteAllText("$app\phantom.exe", 'not a program') } else { Remove-Item "$app\phantom.exe" }
    foreach ($try in @('update', $Setup), @('remove', "$app\unins000.exe")) {
        $code = Run "$how-$($try[0])" $try[1]
        Check "$how, $($try[0]) with the app running: an exit code that says so" ($code -ne 0)
        $said = Get-Content -Raw "$logs\$how-$($try[0]).txt"
        Check "$how, $($try[0]): it names what's in use" ($said -match "couldn't be closed" -and $said -match 'phantom-gui\.exe')
        Check "$how, $($try[0]): the app stays installed" ((Test-Path "$app\phantom-gui.exe") -and (Test-Path $menu) -and (Test-Path "HKCU:\$($ours[-1])"))
        BothRun
    }
}
Copy-Item $cli "$app\phantom.exe"
& "$app\phantom.exe" quit
Check 'quit' ($LASTEXITCODE -eq 0)
[IO.File]::WriteAllText("$app\phantom.exe", 'not a program')
Check 'nothing running, a damaged one is repaired' ((Run 'repair' $Setup) -eq 0 -and (Same $released (Hashes)))

"`nA service that hangs"
Mark
$marked = Hashes
$list = & "$app\phantom.exe" list | Out-String
Check "the torrent is still listed: $list" ($list -match 'film.mkv')
$service = Get-Process phantom-service
[Native.Api]::NtSuspendProcess($service.Handle) | Out-Null
try {
    foreach ($try in @('update', $Setup, 7), @('remove', "$app\unins000.exe", $null)) {
        $code = Run "hung-$($try[0])" $try[1]
        Check "$($try[0]): an exit code that says so" ($(if ($try[2]) { $code -eq $try[2] } else { $code -ne 0 }))
        $said = Get-Content -Raw "$logs\hung-$($try[0]).txt"
        Check "$($try[0]): it names the service" ($said -match "couldn't be closed" -and $said -match "phantom-service.exe \(process $($service.Id)\)")
        Check "$($try[0]): nothing is changed" ((Same $marked (Hashes)) -and (Test-Path $menu) -and (PathNow) -ceq "$long;$app|ExpandString")
    }
} finally { [Native.Api]::NtResumeProcess($service.Handle) | Out-Null }

"`nRemoving it, with the app and the service running"
Start-Process "$app\phantom-gui.exe"
BothRun
Check 'exit code 0' ((Run 'remove' "$app\unins000.exe") -eq 0)
# The uninstaller's own file goes just after it has answered.
for ($i = 0; (Test-Path $app) -and $i -lt 100; $i++) { Start-Sleep -Milliseconds 100 }
Check 'its folder, Start menu entry and registry keys are gone' (-not (@($app, $menu) + ($ours | ForEach-Object { "HKCU:\$_" }) | Where-Object { Test-Path $_ }))
Check 'it is no app of Windows'' Settings any more' ((Get-Item 'HKCU:\Software\RegisteredApplications').Property -notcontains 'Phantom')
Check 'the PATH is as it was' ((PathNow) -ceq $path)
Check 'the other client''s keys are as they were' (((Exported 'Software\Classes\magnet') -ceq $theirs[0]) -and ((Exported 'Software\Classes\.torrent') -ceq $theirs[1]))
Check 'the downloads and the list of torrents stay' ((Test-Path "$env:PHANTOM_DOWNLOAD_DIR\film.mkv") -and (Get-ChildItem $env:PHANTOM_DATA_DIR).Count -gt 1)

"`nThe PATH's box, and no other client"
Remove-Item -Recurse "$classes\magnet", "$classes\.torrent", "$classes\Other.Torrent"
SetPath $null
Run 'no-path' $Setup | Out-Null
Check 'a PATH of its own where there was none' ((PathNow) -ceq "$app|ExpandString")
Check "with no other client it opens both ($(Opens 'magnet'), $(Opens '.torrent'))" ((Opens 'magnet') -like '*phantom-gui*' -and (Opens '.torrent') -like '*phantom-gui*')
& "$env:ComSpec" /c "set PATH=$app&& phantom --help" | Select-Object -First 1
Run 'unticked' $Setup '/TASKS=""' | Out-Null
Check 'and still does after an update' ((Opens 'magnet') -like '*phantom-gui*' -and (Opens '.torrent') -like '*phantom-gui*')
Check 'unticked, it is taken out' ($null -eq (PathNow))
# A REG_SZ that ends in a ;, and the person's own ways of writing the folder.
SetPath 'C:\First;' 'String'
# Ticked again: setup remembers that it was unticked.
Run 'string' $Setup '/TASKS="path"' | Out-Null
Check 'a REG_SZ stays one, and keeps its closing ;' ((PathNow) -ceq "C:\First;$app;|String")
foreach ($own in "`"$app`"", "$app\", "`"$app\`"") {
    SetPath "C:\First;$own" 'String'
    Run 'own' $Setup '/TASKS="path"' | Out-Null
    Check "$own is not added again" ((PathNow) -ceq "C:\First;$own|String")
}
SetPath "C:\First;$app;C:\Last;" 'String'
Run 'remove-2' "$app\unins000.exe" | Out-Null
Check 'taken out from between two others' ((PathNow) -ceq 'C:\First;C:\Last;|String')
Check 'no key for either is left behind' (-not (Test-Path "$classes\.torrent") -and -not (Test-Path "$classes\magnet"))

"`nAnother client that Windows' Settings list, as most do"
New-Item -Force "$classes\Other.Magnet\shell\open\command" -Value '"C:\Windows\System32\notepad.exe" "%1"' | Out-Null
New-Item -Force "$classes\magnet" -Value 'URL:magnet' | Set-ItemProperty -Name 'URL Protocol' -Value ''
New-Item -Force 'HKCU:\Software\Other\UrlAssociations' | Set-ItemProperty -Name 'magnet' -Value 'Other.Magnet'
Set-ItemProperty 'HKCU:\Software\RegisteredApplications' 'Other' 'Software\Other'
Check 'the other client opens magnet links' ((Opens 'magnet') -like '*notepad*')
Run 'install-3' $Setup | Out-Null
Check "Windows asks the person which ($(Opens 'magnet'))" ((Opens 'magnet') -like '*OpenWith*')
# Damaged, with nothing running: it's removed all the same.
[IO.File]::WriteAllText("$app\phantom.exe", 'not a program')
Check 'exit code 0' ((Run 'remove-3' "$app\unins000.exe") -eq 0)
Check 'the other client opens them again' ((Opens 'magnet') -like '*notepad*')
"`nAll as it should be"
