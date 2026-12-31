# Installs the MSI for this user, checks what it put on disk and removes it.
# With -Signing it also reads the signatures, those inside -Zip included: "release-signing" must be valid
# and carry a timestamp, any other policy only has to be there, because a
# test certificate is trusted by no machine.
param([Parameter(Mandatory)][string]$Msi, [string]$Zip, [string]$Signing = "none")
$ErrorActionPreference = "Stop"
$programs = "chilpa-qt.exe", "chilpa-asio-host64.exe", "chilpa-asio-host32.exe"

function Assert-Signed([string]$Path) {
  if ($Signing -eq "none") { return }
  $signature = Get-AuthenticodeSignature -LiteralPath $Path
  if (-not $signature.SignerCertificate) { throw "$Path is not signed" }
  if ($signature.Status -eq "HashMismatch") { throw "$Path changed after it was signed" }
  if ($Signing -eq "release-signing") {
    if ($signature.Status -ne "Valid") { throw "$Path has no valid signature: $($signature.StatusMessage)" }
    if (-not $signature.TimeStamperCertificate) { throw "$Path has no timestamp" }
  }
  Write-Host "$(Split-Path $Path -Leaf): $($signature.Status), $($signature.SignerCertificate.Subject)"
}

$Msi = (Resolve-Path $Msi).Path
Assert-Signed $Msi
if ($Zip) {
  $portable = Join-Path ([IO.Path]::GetTempPath()) "chilpa-portable-$PID"
  Expand-Archive -LiteralPath $Zip -DestinationPath $portable
  foreach ($name in $programs) { Assert-Signed (Join-Path $portable "Chilpa\$name") }
  Remove-Item -Recurse -Force $portable
}
$install = Start-Process msiexec.exe -ArgumentList "/i `"$Msi`" /qn /norestart /l*v install.log" -Wait -PassThru
if ($install.ExitCode -ne 0) { Get-Content install.log -Tail 40; throw "the MSI install failed: $($install.ExitCode)" }
$folder = Join-Path $env:LOCALAPPDATA "Programs\Chilpa"
foreach ($name in $programs + "Qt6Core.dll", "platforms\qwindows.dll", "licenses\LICENSE") {
  if (-not (Test-Path (Join-Path $folder $name))) { throw "the MSI did not install $name" }
}
foreach ($name in $programs) { Assert-Signed (Join-Path $folder $name) }
$shortcut = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Chilpa.lnk"
if (-not (Test-Path $shortcut)) { throw "the MSI made no Start menu shortcut" }
$uninstall = Start-Process msiexec.exe -ArgumentList "/x `"$Msi`" /qn /norestart" -Wait -PassThru
if ($uninstall.ExitCode -ne 0) { throw "the MSI uninstall failed: $($uninstall.ExitCode)" }
if (Test-Path (Join-Path $folder "chilpa-qt.exe")) { throw "the uninstall left chilpa-qt.exe" }
