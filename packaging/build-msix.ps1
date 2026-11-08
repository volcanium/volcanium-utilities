<#
.SYNOPSIS
  Construit le paquet MSIX de Volcanium Utilities.

.DESCRIPTION
  1. compile l'application en mode release ;
  2. produit les images du paquet (tuiles, icône du menu Démarrer, Store) depuis l'icône vectorielle ;
  3. génère le manifeste, l'index des ressources (resources.pri) et le paquet .msix.

  Pour le Store, envoyer le .msix non signé dans le Centre partenaires : Microsoft le signe.
  Pour l'essayer sur un poste, utiliser -Sign (certificat de test, à approuver une fois à la main).

.PARAMETER Publisher
  Éditeur du paquet. Pour le Store : la valeur « Publisher » de l'identité du produit
  (Centre partenaires, Gestion des produits, Identité du produit), du type CN=XXXXXXXX-....

.PARAMETER IdentityName
  Nom d'identité du paquet. Pour le Store : la valeur « Package/Identity/Name ».

.EXAMPLE
  .\packaging\build-msix.ps1 -Sign
  .\packaging\build-msix.ps1 -Publisher "CN=..." -IdentityName "12345Volcanium.VolcaniumUtilities" -PublisherDisplayName "Volcanium Studio"
#>
[CmdletBinding()]
param(
    [string]$Publisher = 'CN=Volcanium Studio',
    [string]$IdentityName = 'VolcaniumStudio.VolcaniumUtilities',
    [string]$PublisherDisplayName = 'Volcanium Studio',
    [string]$Version,
    [string]$RuntimeName = 'Microsoft.WindowsAppRuntime.2',
    [switch]$Sign,
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
Set-Location $project

# --- Version : celle de Cargo.toml, avec un dernier nombre à 0 (réservé par le Store).
if (-not $Version) {
    $line = Select-String -Path (Join-Path $project 'Cargo.toml') -Pattern '^\s*version\s*=\s*"([^"]+)"' | Select-Object -First 1
    if (-not $line) { throw 'Version introuvable dans Cargo.toml.' }
    $Version = "$($line.Matches[0].Groups[1].Value).0"
}
if ($Version -notmatch '^\d+\.\d+\.\d+\.\d+$') { throw "Version invalide : $Version (attendu : a.b.c.d)" }

# --- Outils du SDK Windows.
$sdkBin = Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin' -Directory -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -match '^10\.' -and (Test-Path (Join-Path $_.FullName 'x64\makeappx.exe')) } |
    Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
if (-not $sdkBin) { throw 'makeappx.exe introuvable : installer le SDK Windows 10/11.' }
$tools = Join-Path $sdkBin.FullName 'x64'
$makeappx = Join-Path $tools 'makeappx.exe'
$makepri = Join-Path $tools 'makepri.exe'
$signtool = Join-Path $tools 'signtool.exe'

# --- 1. Compilation.
if (-not $SkipBuild) {
    Write-Host '==> Compilation (release)...'
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw 'La compilation a échoué.' }
}
$exe = Join-Path $project 'target\release\volcanium-utilities.exe'
if (-not (Test-Path $exe)) { throw "Exécutable introuvable : $exe" }

# --- 2. Dossier du paquet.
$out = Join-Path $PSScriptRoot 'out'
$layout = Join-Path $out 'layout'
if (Test-Path $layout) { Remove-Item $layout -Recurse -Force }
New-Item -ItemType Directory -Force -Path $layout | Out-Null
Copy-Item $exe $layout

Write-Host '==> Images du paquet...'
$assets = Join-Path $layout 'Assets'
$process = Start-Process -FilePath $exe -ArgumentList '--export-assets', "`"$assets`"" -Wait -PassThru
if ($process.ExitCode -ne 0 -or -not (Test-Path (Join-Path $assets 'StoreLogo.scale-100.png'))) {
    throw 'La génération des images a échoué.'
}

# --- 3. Manifeste : la dépendance au runtime reprend ce qui est installé (éditeur et version).
$runtime = Get-AppxPackage -Name $RuntimeName -ErrorAction SilentlyContinue |
    Sort-Object { [version]$_.Version } -Descending | Select-Object -First 1
if ($runtime) {
    $runtimePublisher = $runtime.Publisher
    $runtimeMin = "$(([version]$runtime.Version).Major).0.0.0"
} else {
    Write-Warning "$RuntimeName n'est pas installé ici ; valeurs par défaut utilisées."
    $runtimePublisher = 'CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US'
    $runtimeMin = '2.0.0.0'
}
$manifest = Get-Content (Join-Path $PSScriptRoot 'AppxManifest.template.xml') -Raw -Encoding UTF8
$values = @{
    IDENTITY_NAME          = $IdentityName
    PUBLISHER              = $Publisher
    PUBLISHER_DISPLAY_NAME = $PublisherDisplayName
    VERSION                = $Version
    RUNTIME_NAME           = $RuntimeName
    RUNTIME_MIN_VERSION    = $runtimeMin
    RUNTIME_PUBLISHER      = $runtimePublisher
}
foreach ($key in $values.Keys) {
    $manifest = $manifest.Replace("{{$key}}", [System.Security.SecurityElement]::Escape($values[$key]))
}
$manifestPath = Join-Path $layout 'AppxManifest.xml'
[System.IO.File]::WriteAllText($manifestPath, $manifest, (New-Object System.Text.UTF8Encoding($false)))

# --- 4. Index des ressources (choix de la bonne image selon l'échelle et la taille).
Write-Host '==> Index des ressources...'
$priConfig = Join-Path $out 'priconfig.xml'
& $makepri createconfig /cf $priConfig /dq fr-FR /pv 10.0.0 /o | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'makepri createconfig a échoué.' }
# Un seul resources.pri : on retire le découpage automatique en paquets de ressources par échelle.
$priXml = [xml](Get-Content $priConfig -Raw)
$packaging = $priXml.resources.packaging
if ($packaging) { [void]$priXml.resources.RemoveChild($packaging) }
$priXml.Save($priConfig)
& $makepri new /pr $layout /cf $priConfig /mn $manifestPath /of (Join-Path $layout 'resources.pri') /o | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'makepri new a échoué.' }

# --- 5. Paquet.
$package = Join-Path $out "VolcaniumUtilities_${Version}_x64.msix"
Write-Host '==> Paquet MSIX...'
& $makeappx pack /d $layout /p $package /o
if ($LASTEXITCODE -ne 0) { throw 'makeappx a échoué.' }

# --- 6. Signature de test (facultative).
if ($Sign) {
    $cert = Get-ChildItem Cert:\CurrentUser\My | Where-Object { $_.Subject -eq $Publisher -and $_.NotAfter -gt (Get-Date) } | Select-Object -First 1
    if (-not $cert) {
        Write-Host '==> Création d''un certificat de test...'
        $cert = New-SelfSignedCertificate -Type Custom -Subject $Publisher -KeyUsage DigitalSignature `
            -FriendlyName 'Volcanium Utilities (test)' -CertStoreLocation 'Cert:\CurrentUser\My' `
            -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
    }
    $cer = Join-Path $out 'VolcaniumUtilities-test.cer'
    Export-Certificate -Cert $cert -FilePath $cer | Out-Null
    & $signtool sign /fd SHA256 /sha1 $cert.Thumbprint $package
    if ($LASTEXITCODE -ne 0) { throw 'La signature a échoué.' }
    Write-Host ''
    Write-Host 'Pour installer ce paquet de test, approuver une fois le certificat (PowerShell administrateur) :'
    Write-Host "  Import-Certificate -FilePath `"$cer`" -CertStoreLocation Cert:\LocalMachine\TrustedPeople"
    Write-Host "puis double-cliquer sur le .msix, ou : Add-AppxPackage `"$package`""
}

Write-Host ''
Write-Host "Paquet : $package"
Write-Host "Identité : $IdentityName   Éditeur : $Publisher   Version : $Version"
