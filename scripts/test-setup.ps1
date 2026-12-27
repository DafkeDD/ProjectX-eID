# Test (in CI, op Windows) de setup: over een oude release met het Node-programma heen, met behoud van
# instellingen, terug naar die release, en verwijderen. Verandert de installatie van deze gebruiker!
param([Parameter(Mandatory)][string]$OldSetup, [Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$StandaloneExe)

$ErrorActionPreference = "Stop"
$dir = "$env:LOCALAPPDATA\DafkeDD\eid"
$exe = "$dir\dafke-eid.exe"
$shortcut = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\DafkeDD eID testen.url"
$uninstallRoot = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall"
if (Test-Path $exe) { throw "dafke-eid is hier al geïnstalleerd ($exe); deze test zou dat verwijderen" }

# Niet Start-Process -Wait: dat wacht ook op alle kindprocessen, en het programma blijft draaien.
function RunAndWait([string]$file, [string[]]$arguments, [string]$what) {
  $p = Start-Process (Resolve-Path $file).Path -ArgumentList $arguments -PassThru
  if (-not $p.WaitForExit(180000)) { throw "$what hangt" }
  if ($p.ExitCode -ne 0) { throw "$what gaf code $($p.ExitCode)" }
}
function Info { try { Invoke-RestMethod http://127.0.0.1:47820/v1/test/info -Headers @{ "Sec-Fetch-Site" = "same-origin" } -TimeoutSec 2 } catch { $null } }
function Expect([bool]$ok, [string]$what) {
  if (-not $ok) {
    Get-Content "$dir\dafke-eid.log" -Tail 20 -ErrorAction SilentlyContinue | Write-Host
    throw "Mislukt: $what"
  }
  Write-Host "ok: $what"
}
function WaitFor([scriptblock]$check, [string]$what) {
  for ($i = 0; $i -lt 30 -and -not (& $check); $i++) { Start-Sleep 1 }
  Expect ([bool](& $check)) $what
}
function RunValue { (Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -ErrorAction SilentlyContinue)."DafkeDD eID" }
function AppEntries { @(Get-ChildItem $uninstallRoot -ErrorAction SilentlyContinue | Where-Object { $_.GetValue("DisplayName") -like "DafkeDD eID*" }).Count }
function ExpectGone {
  WaitFor { -not (Test-Path $dir) } "map verwijderd"
  Expect (-not (Info)) "programma gestopt"
  Expect (-not (RunValue)) "autostart weg"
  Expect (-not (Test-Path $shortcut)) "snelkoppeling weg"
  Expect ((AppEntries) -eq 0) "geen vermelding meer in Apps"
}
$silent = @("/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART")

Write-Host "`n== Oude release (Node), met eigen instellingen"
RunAndWait $OldSetup ($silent + "/AUTHORIGINS=https://sso.voorbeeld.be") "oude setup"
WaitFor { (Info).platform -like "*Node*" } "Node-programma draait"
& $exe config --add-origin https://behouden.voorbeeld.be
Expect ($LASTEXITCODE -eq 0) "website toegevoegd"

Write-Host "`n== Nieuwe setup erover"
RunAndWait $Setup $silent "nieuwe setup"
WaitFor { (Info).platform -like "*Rust*" } "Rust-programma draait"
$info = Info
Expect ($info.origins -contains "https://behouden.voorbeeld.be") "toegevoegde website behouden"
Expect ($info.origins -contains "https://pasport.dafkedd.be") "ingebakken websites aanwezig"
Expect ($info.authOrigins -contains "https://sso.voorbeeld.be") "aanmeldsite behouden"
Expect ((Get-Item $exe).Length -lt 10MB) "programma kleiner dan 10 MB ($((Get-Item $exe).Length) bytes)"
Expect ((AppEntries) -eq 1) "één vermelding in Apps"
Expect ([bool](RunValue)) "autostart staat aan"
Expect (Test-Path $shortcut) "snelkoppeling staat er"
& $exe read --mock
Expect ($LASTEXITCODE -eq 0) "read --mock"
& $exe diag
Expect ($LASTEXITCODE -eq 0) "diag (echte Windows-kaartdienst, zonder lezer)"
& $exe config --add-origin https://rust.voorbeeld.be
Expect ($LASTEXITCODE -eq 0) "website toevoegen herstart het programma"
Expect ((Info).origins -contains "https://rust.voorbeeld.be") "nieuwe website actief"

$page = @{ Origin = "http://127.0.0.1:47820" }
$metingen = New-Item -ItemType Directory -Force "$env:TEMP\eid-metingen"
$body = @{ devices = @(@{ name = "Tonoref"; type = "folder"; path = $metingen.FullName }) } | ConvertTo-Json -Depth 4
Invoke-RestMethod http://127.0.0.1:47820/v1/test/devices -Method Post -Headers $page -ContentType "application/json" -Body $body | Out-Null
function TrayShown { (Get-Content "$dir\dafke-eid.log" -Encoding utf8 | Select-String "Icoontje naast de klok getoond").Count }
WaitFor { TrayShown } "icoontje naast de klok"
$before = TrayShown
function DeviceConnected { try { (Invoke-RestMethod http://127.0.0.1:47820/v1/test/devices -Headers $page -TimeoutSec 2).devices[0].connected } catch { $false } }
WaitFor { DeviceConnected } "toestel ingesteld (map)"

Write-Host "`n== Autostart zoals bij het aanmelden in Windows"
Get-Process dafke-eid | Stop-Process -Force
WaitFor { -not (Info) } "gestopt"
$script = [regex]::Match((RunValue), '"([^"]+)"').Groups[1].Value
Start-Process wscript.exe -ArgumentList "//E:jscript", "//B", "`"$script`""
WaitFor { (Info).platform -like "*Rust*" } "autostart start het programma"
WaitFor { (TrayShown) -gt $before } "icoontje ook na het aanmelden"

Write-Host "`n== Terug naar de oude release"
RunAndWait $OldSetup $silent "oude setup"
WaitFor { (Info).platform -like "*Node*" } "Node-programma draait weer"
Expect ((Info).origins -contains "https://rust.voorbeeld.be") "instellingen behouden"

Write-Host "`n== Nieuwe setup en verwijderen via Windows"
RunAndWait $Setup $silent "nieuwe setup"
WaitFor { (Info).platform -like "*Rust*" } "Rust-programma draait"
WaitFor { DeviceConnected } "toestel nog ingesteld na heen en terug"
RunAndWait "$dir\unins000.exe" $silent "verwijderen"
ExpectGone

Write-Host "`n== Los programma, zonder setup"
RunAndWait $StandaloneExe @("install", "--silent", "--token", "geheim") "install met token"
Expect ((Info).platform -like "*Rust*") "programma draait"
Expect ((AppEntries) -eq 1) "vermelding in Apps"
RunAndWait $exe @("uninstall", "--silent") "uninstall"
ExpectGone
Write-Host "`nAlles in orde."
