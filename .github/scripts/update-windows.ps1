# Update the published 1.0 to the new build on Windows, with the app open.
#
#   pwsh .github/scripts/update-windows.ps1      (after `tauri build --bundles nsis,msi`)
#
# 1. The .msi over the 1.0 .msi, through install.ps1, which keeps the kind.
# 2. setup.exe over setup.exe, started as a double-click starts it: no options.
# 3. The .msi over that setup.exe copy.
#
# Each time the settings and the saved key survive, the new version can read
# the key, and one copy is left. Not covered: clicking through setup.exe over
# an .msi copy, which Tauri's own page handles by removing the .msi first.
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot/../.."
$script:Fails = 0
$script:Case = ''
function Is($what, $got, $want) {
  if ("$got" -eq "$want") { Write-Host "PASS [update $script:Case] ${what}: $got" }
  else { Write-Host "FAIL [update $script:Case] ${what}: '$got', wanted '$want'"; $script:Fails++ }
}
$Identifier = 'io.github.alveeerahman.mr-usage'
$Want = (Get-Content src-tauri/tauri.conf.json -Raw | ConvertFrom-Json).version
$NewSetup = (Get-ChildItem target/release/bundle/nsis/*.exe | Select-Object -First 1).FullName
$NewMsi = (Get-ChildItem target/release/bundle/msi/*.msi | Select-Object -First 1).FullName
$Work = Join-Path $env:RUNNER_TEMP 'mr-usage-update'
New-Item -ItemType Directory -Force "$Work/old", "$Work/new" | Out-Null
$Release = 'https://github.com/AlveeeRahman/mr-usage/releases/download/v1.0.0'
foreach ($f in 'Mr.Usage_1.0.0_x64-setup.exe', 'Mr.Usage_1.0.0_x64_en-US.msi', 'SHA256SUMS.txt') {
  Invoke-WebRequest -UseBasicParsing -Uri "$Release/$f" -OutFile "$Work/old/$f"
}
Copy-Item $NewSetup, $NewMsi "$Work/new"

function Entries {
  @('HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall',
    'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall',
    'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall' |
    Where-Object { Test-Path $_ } | ForEach-Object { Get-ChildItem $_ } | ForEach-Object { Get-ItemProperty $_.PSPath } |
    Where-Object { $_.DisplayName -like 'Mr. Usage*' })
}
function Exes {
  @(Get-ChildItem -Path "$env:LOCALAPPDATA", "$env:ProgramFiles", "${env:ProgramFiles(x86)}" -Filter 'mr-usage.exe' -Recurse -ErrorAction SilentlyContinue -Depth 2)
}
function Running { @(Get-Process -Name 'mr-usage' -ErrorAction SilentlyContinue) }
function Until($seconds, [scriptblock] $test) {
  for ($i = 0; $i -lt $seconds * 2; $i++) { if (& $test) { return $true }; Start-Sleep -Milliseconds 500 }
  return $false
}
function Settings { Join-Path $env:APPDATA "$Identifier\settings.json" }
function Enabled { ((Get-Content (Settings) -Raw | ConvertFrom-Json).enabled -join ',') }
function Start-App {
  Start-Process -FilePath (Exes)[0].FullName
  [void] (Until 30 { $p = Running; $p.Count -ge 1 -and $p[0].MainWindowTitle -eq 'Mr. Usage' })
  Start-Sleep 4
}
function Stop-App {
  [void] (Until 30 { (Running).MainWindowTitle -eq 'Mr. Usage' })
  Running | ForEach-Object { [void] $_.CloseMainWindow() }
  if (-not (Until 15 { (Running).Count -eq 0 })) { Is 'the app closed' $false $true; Running | Stop-Process -Force }
}

# A copy in use: a saved key, every setting changed, the window open.
function Use-Old($version) {
  # 1.0 had xAI, and later versions do not.
  & cmdkey.exe /generic:xai.mr-usage /user:xai /pass:left-over | Out-Null
  Is '1.0 is installed' ((Entries).DisplayVersion -join ',') $version
  New-Item -ItemType Directory -Force (Split-Path (Settings)) | Out-Null
  '{"pollIntervalSecs":900,"enabled":["serpapi","xai"],"theme":"dark","pinned":["tavily","xai","serpapi"],"collapsed":["tavily","xai"],"view":"pinned","providerConfig":{"azurequantum":"kept/as/typed","xai":"team"},"window":{"x":90,"y":70,"width":700,"height":620,"maximized":false}}' |
    Set-Content (Settings) -NoNewline
  Start-App
}
function Check-New($where) {
  $e = Entries
  Is 'one entry in the list of programs' $e.Count 1
  Is 'and it is the new version' ($e.DisplayVersion -join ',') $Want
  $x = Exes
  Is 'one program file' $x.Count 1
  Is 'in the right folder' ($x[0].DirectoryName) $where
  Is 'and it is the new version' ($x[0].VersionInfo.ProductVersion) $Want
  Is 'the key of a provider that left is gone' (Until 20 { -not ((& cmdkey.exe /list) -match 'xai\.mr-usage') }) $true
  # The app writes the file when it closes, without the provider that left.
  if ((Running).Count) { Stop-App }
  $s = Get-Content (Settings) -Raw | ConvertFrom-Json
  Is 'settings are unchanged' "$($s.pollIntervalSecs) $($s.theme) $($s.view) $($s.pinned -join ',') $($s.collapsed -join ',') $($s.providerConfig.azurequantum) $($s.enabled -join ',')" '900 dark pinned tavily,serpapi tavily kept/as/typed serpapi'
  # With nothing enabled, a start turns on the providers whose key it can read.
  $s.enabled = @()
  $s | ConvertTo-Json -Depth 5 | Set-Content (Settings) -NoNewline
  Start-App
  Is 'the new version reads the old key' (Enabled) 'serpapi'
  Is 'one copy runs' (Running).Count 1
}

# Credential Manager, under the name the app uses.
& cmdkey.exe /generic:serpapi.mr-usage /user:serpapi "/pass:update-$([guid]::NewGuid().ToString('N'))" | Out-Null

# An earlier setup.exe leaves its folder in the registry, and an .msi goes there.
Remove-Item 'HKCU:\Software\github\Mr. Usage' -Recurse -ErrorAction SilentlyContinue

$script:Case = 'msi over msi'
Start-Process -FilePath msiexec.exe -ArgumentList '/i', "`"$Work\old\Mr.Usage_1.0.0_x64_en-US.msi`"", '/qn', '/norestart' -Wait
Use-Old '1.0.0'
./installers/install.ps1 -From "$Work/new"
Is 'and opens the new version' (Until 30 { $p = Running; $p.Count -eq 1 -and $p[0].MainWindowTitle -eq 'Mr. Usage' }) $true
Check-New "$env:ProgramFiles\Mr. Usage"

Stop-App
Start-Process -FilePath msiexec.exe -ArgumentList '/x', "`"$NewMsi`"", '/qn', '/norestart' -Wait
Is 'nothing is left after removing it' "$((Entries).Count) $((Exes).Count)" '0 0'

$script:Case = 'setup over setup'
Start-Process -FilePath "$Work/old/Mr.Usage_1.0.0_x64-setup.exe" -ArgumentList '/S' -Wait
Use-Old '1.0.0'
$shortcut = "$env:USERPROFILE\Desktop\Mr. Usage.lnk"
Remove-Item $shortcut -ErrorAction SilentlyContinue
$old = (Running)[0].Id
Start-Process -FilePath $NewSetup
Is 'it updates without a question' (Until 120 { (Entries).DisplayVersion -eq $Want -and @(Get-Process | Where-Object Name -like 'Mr. Usage_*').Count -eq 0 }) $true
Is 'and opens the new version' (Until 30 { $p = Running; $p.Count -eq 1 -and $p[0].Id -ne $old -and $p[0].MainWindowTitle -eq 'Mr. Usage' }) $true
Is 'a removed desktop shortcut stays removed' (Test-Path $shortcut) $false
Check-New "$env:LOCALAPPDATA\Mr. Usage"
$refused = ''
try { ./installers/install.ps1 -From "$Work/old" } catch { $refused = $_.Exception.Message }
Is 'an older installer is refused' ($refused -match 'is older. Nothing was changed') $true

$script:Case = 'msi over setup'
$p = Start-Process -FilePath msiexec.exe -ArgumentList '/i', "`"$NewMsi`"", '/qn', '/norestart', '/l*v', "`"$Work/msi.log`"" -Wait -PassThru
Is 'the installer finished' $p.ExitCode 0
[void] (Until 30 { (Entries).Count -eq 1 })
Check-New "$env:ProgramFiles\Mr. Usage"
Stop-App
./installers/install.ps1 -Uninstall
Is 'uninstalling removes everything' "$((Entries).Count) $((Exes).Count) $([bool] ((& cmdkey.exe /list) -match 'mr-usage'))" '0 0 False'
if ($script:Fails -and (Test-Path "$Work/msi.log")) { Get-Content "$Work/msi.log" | Select-String -Pattern 'SETUPEXE|RemoveSetupExeCopy|INSTALLDIR|Return value 3' | Select-Object -First 40 }
Write-Host "UPDATE windows: $script:Fails failure(s)"
exit $script:Fails
