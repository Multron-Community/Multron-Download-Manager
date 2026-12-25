param(
  [string]$Installer,
  [string]$Portable
)
$ErrorActionPreference = 'Stop'
$failed = $false
$exeName = 'multron-download-manager.exe'

function Test-Launch([string]$exe, [string]$label) {
  $logDir = Join-Path ([IO.Path]::GetTempPath()) ("mdm-launch-" + [guid]::NewGuid())
  New-Item -ItemType Directory -Path $logDir | Out-Null
  $out = Join-Path $logDir 'out.log'
  $err = Join-Path $logDir 'err.log'
  $env:RUST_LOG = 'info'
  $env:NO_COLOR = '1'
  $p = Start-Process -FilePath $exe -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
  $null = $p.Handle
  Start-Sleep -Seconds 30
  $ok = $true
  if ($p.HasExited) {
    Write-Host "::error::$label quit after less than 30 seconds (exit code $($p.ExitCode))"
    $ok = $false
  } else {
    Stop-Process -Id $p.Id -Force
    Get-Process -Name 'multron-download-manager', 'multron-http-helper' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  }
  Start-Sleep -Seconds 2
  $log = @(Get-Content $out -ErrorAction SilentlyContinue) + @(Get-Content $err -ErrorAction SilentlyContinue)
  $esc = [char]27
  $log = $log | ForEach-Object { $_ -replace "$esc\[[0-9;]*m", '' }
  Write-Host "----- $label log of the first 30 seconds -----"
  $log | ForEach-Object { Write-Host $_ }
  Write-Host '-----------------------------------------------'
  foreach ($line in $log) {
    if ($line -match 'panicked at|STATUS_ACCESS_VIOLATION|stack overflow') {
      Write-Host "::error::crash in ${label}: $line"; $ok = $false
    } elseif ($line -cmatch '\sERROR\s') {
      Write-Host "::error::error logged by ${label}: $line"; $ok = $false
    } elseif ($line -cmatch '\sWARN\s') {
      Write-Host "::warning::warning logged by ${label}: $line"
    }
  }
  if ($ok) { Write-Host "$label ran for 30 seconds without errors." }
  return $ok
}

function Test-Cli([string]$cli, [string]$label) {
  if (-not (Test-Path $cli)) { Write-Host "::error::$label has no multron.exe"; return $false }
  $version = (& $cli version | Out-String).Trim()
  if ($LASTEXITCODE -ne 0 -or $version -notmatch '^\d+\.\d+\.\d+') {
    Write-Host "::error::multron.exe version in $label printed '$version' (exit code $LASTEXITCODE)"
    return $false
  }
  $help = (& $cli help | Out-String)
  if ($help -notmatch 'add <link') { Write-Host "::error::multron.exe help in $label does not list the commands"; return $false }
  $null = & $cli --no-start status 2>&1
  if ($LASTEXITCODE -ne 3) {
    Write-Host "::error::multron.exe --no-start status in $label should report that the app is not running (exit code 3), got $LASTEXITCODE"
    return $false
  }
  Write-Host "multron.exe in $label works (version $version)."
  return $true
}

function Test-HasCli([string]$exe) {
  $text = (Get-Item $exe).VersionInfo.ProductVersion
  $found = [regex]::Match("$text", '\d+\.\d+\.\d+')
  if (-not $found.Success) { return $true }
  if ([version]$found.Value -ge [version]'1.2.2') { return $true }
  Write-Host "::notice::version $($found.Value) is older than the multron command (1.2.2), so it is not checked"
  return $false
}

function Test-Runtime([string]$dir) {
  $found = [regex]::Match("$((Get-Item (Join-Path $dir $exeName)).VersionInfo.ProductVersion)", '\d+\.\d+\.\d+')
  if ($found.Success -and [version]$found.Value -lt [version]'1.4.0') {
    Write-Host "::notice::version $($found.Value) still needs the Visual C++ runtime, so its libraries are not checked"
    return $true
  }
  $programs = @($exeName, 'multron-http-helper.exe', 'multron.exe') | ForEach-Object { Join-Path $dir $_ } | Where-Object { Test-Path $_ }
  python (Join-Path $PSScriptRoot 'windows-imports.py') @programs | Out-Host
  return $LASTEXITCODE -eq 0
}

function Test-UserPath([string]$dir) {
  $paths = [Environment]::GetEnvironmentVariable('Path', 'User')
  return (";$paths;").ToUpperInvariant().Contains(";$($dir.ToUpperInvariant());")
}

if ($Installer) {
  $installer = (Resolve-Path $Installer).Path
  $dir = Join-Path ([IO.Path]::GetTempPath()) ("mdm-install-" + [guid]::NewGuid())
  Write-Host "Installing $installer into $dir"
  $p = Start-Process -FilePath $installer -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/CURRENTUSER', "/DIR=`"$dir`"", "/LOG=`"$dir-setup.log`"" -Wait -PassThru
  if ($p.ExitCode -ne 0) {
    Write-Host "::error::the installer failed with exit code $($p.ExitCode)"
    Get-Content "$dir-setup.log" -ErrorAction SilentlyContinue | Select-Object -Last 40 | ForEach-Object { Write-Host $_ }
    exit 1
  }
  $exe = Join-Path $dir $exeName
  if (-not (Test-Path $exe)) { Write-Host "::error::the installer did not create $exe"; exit 1 }
  foreach ($need in @('multron-http-helper.exe', 'multron.exe', 'browser-extension')) {
    if (-not (Get-ChildItem -Path $dir -Recurse -Filter $need -ErrorAction SilentlyContinue)) {
      Write-Host "::warning::$need was not found in the installation"
    }
  }
  $uninstallKey = Get-ChildItem 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall' -ErrorAction SilentlyContinue |
    Where-Object { $_.PSChildName -like '*7E3C2B1A-4D5F-4B8E-9C1A-6F2D3E4B5A61*' }
  if (-not $uninstallKey) { Write-Host '::error::the installer did not register an uninstall entry'; $failed = $true }
  if (Test-HasCli $exe) {
    if (-not (Test-Cli (Join-Path $dir 'multron.exe') 'the installation')) { $failed = $true }
    if (Test-UserPath $dir) { Write-Host 'The installation folder was added to the user PATH.' } else { Write-Host '::error::the installer did not add its folder to the user PATH'; $failed = $true }
  }
  if (-not (Test-Runtime $dir)) { $failed = $true }
  if (-not (Test-Launch $exe 'the installed app')) { $failed = $true }

  $uninstaller = Get-ChildItem -Path $dir -Filter 'unins*.exe' | Select-Object -First 1
  if (-not $uninstaller) {
    Write-Host '::error::no uninstaller was installed'
    $failed = $true
  } else {
    Start-Process -FilePath $uninstaller.FullName -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -Wait | Out-Null
    $deadline = (Get-Date).AddSeconds(90)
    while ((Test-Path $exe) -and (Get-Date) -lt $deadline) { Start-Sleep -Seconds 2 }
    if (Test-Path $exe) {
      Write-Host '::error::the uninstaller left the program behind'
      $failed = $true
    } else {
      Write-Host 'Uninstalled; the program files are gone.'
    }
    if (Test-UserPath $dir) {
      Write-Host '::error::the uninstaller left its folder in the user PATH'
      $failed = $true
    }
  }
}

if ($Portable) {
  $zip = (Resolve-Path $Portable).Path
  $dir = Join-Path ([IO.Path]::GetTempPath()) ("mdm-portable-" + [guid]::NewGuid())
  Expand-Archive -Path $zip -DestinationPath $dir
  $exe = Get-ChildItem -Path $dir -Recurse -Filter $exeName | Select-Object -First 1
  if (-not $exe) { Write-Host "::error::$exeName is not in the portable zip"; exit 1 }
  if ((Test-HasCli $exe.FullName) -and -not (Test-Cli (Join-Path $exe.DirectoryName 'multron.exe') 'the portable zip')) { $failed = $true }
  if (-not (Test-Runtime $exe.DirectoryName)) { $failed = $true }
  if (-not (Test-Launch $exe.FullName 'the portable app')) { $failed = $true }
  Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue
}

if ($failed) { exit 1 }

exit 0
