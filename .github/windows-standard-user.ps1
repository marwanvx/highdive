# Highdive as a normal user runs it: an account with no administrator rights and a name outside
# ASCII, which no developer's or runner's own account has. It also stands for "another user" against
# the runner's own daemon. For CI only: it creates an account and removes it again.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false

# Built before the account exists, so that nothing is left to build as it.
# The same packages as the step before, or their dependencies would be built once more.
$built = cargo test --locked --no-run --message-format=json --workspace --exclude highdive-ui |
    ForEach-Object { $_ | ConvertFrom-Json } |
    Where-Object { $_.reason -eq 'compiler-artifact' -and $_.executable }
if ($LASTEXITCODE) { throw 'the tests did not build' }
$tests = @($built | Where-Object { $_.profile.test -and $_.manifest_path -match 'crates\\(core|agent|cli)\\' })
$highdive = ($built | Where-Object { $_.target.name -eq 'highdive' -and -not $_.profile.test }).executable

$name = 'Zoë Мир'
$password = ConvertTo-SecureString ('Hd1!' + [guid]::NewGuid().ToString('N')) -AsPlainText -Force
$account = New-LocalUser -Name $name -Password $password
$credential = [pscredential]::new("$env:COMPUTERNAME\$name", $password)
$shared = 'C:\hd-standard'
$daemon = $null
$failed = @()
try {
    Add-LocalGroupMember -SID 'S-1-5-32-545' -Member $name
    New-Item $shared -ItemType Directory -Force | Out-Null
    # Read and run what the runner built.
    icacls $env:GITHUB_WORKSPACE /grant "$($name):(OI)(CI)RX" /Q | Out-Null
    icacls $shared /grant "$($name):(OI)(CI)M" /Q | Out-Null

    # With its own profile and environment, as after signing in.
    function Invoke-AsUser([string]$label, [string]$file, [string[]]$arguments) {
        $out = Join-Path $shared "$label.out"
        $err = Join-Path $shared "$label.err"
        $process = Start-Process $file -ArgumentList $arguments -Credential $credential -LoadUserProfile `
            -UseNewEnvironment -WorkingDirectory $shared -PassThru `
            -RedirectStandardOutput $out -RedirectStandardError $err
        $null = $process.Handle
        if (-not $process.WaitForExit(600000)) { $process.Kill(); throw "$label did not end" }
        $script:said = (Get-Content $out, $err -Encoding utf8 -ErrorAction SilentlyContinue) -join "`n"
        return $process.ExitCode
    }

    $code = Invoke-AsUser 'whoami' 'whoami.exe' @('/groups')
    if ($code -or $said -match 'S-1-5-32-544') { throw "not a standard user: $said" }

    foreach ($test in $tests) {
        $label = "$($test.target.name)-$($test.target.kind[0])"
        # These need what an account that never signed in at the desktop lacks: the media service, its
        # Start menu apps, and (the last three) administrator rights: another owner to pose as, the
        # drive's admin share, and an elevated daemon.
        $skip = 'volume_and_media_answer', 'an_app_in_it_opens', 'a_pipe_another_owner',
            'recycle_bin_cannot_take', 'runs_as_administrator' |
            ForEach-Object { '--skip', $_ }
        $code = Invoke-AsUser $label $test.executable (@('--test-threads=4') + $skip)
        Write-Host "== $label as $name -> $code"
        Write-Host $said
        if ($code) { $failed += $label }
    }

    $code = Invoke-AsUser 'doctor' $highdive @('doctor')
    Write-Host $said
    if ($said -notmatch 'PASS  Runs with normal rights') { $failed += 'doctor' }

    # This account's daemon, and the other one trying to command it.
    $mine = Join-Path $shared 'mine'
    foreach ($var in 'XDG_CONFIG_HOME', 'XDG_STATE_HOME', 'XDG_DATA_HOME', 'XDG_RUNTIME_DIR') {
        New-Item "$mine\$var\highdive" -ItemType Directory -Force | Out-Null
        Set-Item "env:$var" "$mine\$var"
    }
    icacls $mine /grant "$($name):(OI)(CI)M" /Q | Out-Null
    $daemon = Start-Process $highdive -ArgumentList 'daemon' -PassThru -RedirectStandardError "$shared\daemon.err"
    $until = (Get-Date).AddSeconds(30)
    while (-not (Select-String -Path "$shared\daemon.err" -Pattern 'highdive ready' -Quiet)) {
        if ((Get-Date) -gt $until) { throw 'the daemon did not start' }
        Start-Sleep -Milliseconds 200
    }
    $own = & $highdive stop 2>&1
    if ("$own" -notmatch 'idle') { throw "its own user cannot reach the daemon: $own" }
    $code = Invoke-AsUser 'intruder' 'cmd.exe' @('/d', '/c', "set ""XDG_RUNTIME_DIR=$mine\XDG_RUNTIME_DIR"" && ""$highdive"" stop")
    Write-Host "== the other account's stop -> $code : $said"
    if ($code -ne 2 -or $said -notmatch 'denied') { $failed += 'another account reached the daemon' }
}
finally {
    if ($daemon) { $daemon.Kill() }
    Get-Process -IncludeUserName | Where-Object UserName -eq "$env:COMPUTERNAME\$name" | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep 2
    Get-CimInstance Win32_UserProfile | Where-Object SID -eq $account.SID.Value | Remove-CimInstance -ErrorAction Continue
    Remove-LocalUser -Name $name
    icacls $env:GITHUB_WORKSPACE /remove "*$($account.SID.Value)" /Q | Out-Null
    Remove-Item $shared -Recurse -Force -ErrorAction Continue
}
if ($failed) { throw "failed as a standard user: $($failed -join ', ')" }
# Otherwise the step ends with the code of the last program run above.
exit 0
