# For CI's Windows job: makes and mounts drives of other kinds than the runner's own NTFS, from image files, for the tests of
# what the service does on them. Their roots go into PHANTOM_TEST_DRIVES, each after a ';'. Needs an administrator.
$kinds = @(@('R', 'fat32', 300), @('S', 'exfat', 300), @('T', 'ntfs', 300), @('U', 'refs', 4000))
$roots = foreach ($kind in $kinds) {
    $letter, $fs, $size = $kind
    $image = "$env:RUNNER_TEMP\$fs.vhdx"
    $script = "$env:RUNNER_TEMP\$fs.txt"
    @(
        "create vdisk file=`"$image`" maximum=$size type=expandable"
        "select vdisk file=`"$image`""
        'attach vdisk'
        'create partition primary'
        "format fs=$fs label=PH$fs quick"
        "assign letter=$letter"
    ) | Set-Content $script
    diskpart /s $script | Out-Host
    if (Test-Path "${letter}:\") { "${letter}:\" }
}
"PHANTOM_TEST_DRIVES=$($roots -join ';')" | Tee-Object -Append $env:GITHUB_ENV