param(
    [Parameter(Mandatory)][string]$TemplateDirectory,
    [Parameter(Mandatory)][long]$RunId,
    [Parameter(Mandatory)][string]$Version,
    [string]$KeyDirectory
)
$ErrorActionPreference = 'Stop'
$project = (Get-Item -LiteralPath (Join-Path $PSScriptRoot '..\..')).FullName
if (!$KeyDirectory) { $KeyDirectory = Join-Path $project 'Podpis-Lunora' }
$key = Join-Path $KeyDirectory 'mobile.p12'
$credential = Join-Path $KeyDirectory 'mobile.credential'
if (!(Test-Path -LiteralPath $key -PathType Leaf) -or !(Test-Path -LiteralPath $credential -PathType Leaf)) {
    throw 'Wskaz istniejacy klucz Lunory przez -KeyDirectory.'
}
$base = (Get-Item -LiteralPath (Join-Path $TemplateDirectory 'Lunora-Mobile.apk')).FullName
$signer = (Get-Item -LiteralPath (Join-Path $TemplateDirectory 'apksigner.jar')).FullName
$java = Join-Path $env:ProgramFiles 'Android\Android Studio\jbr\bin\java.exe'
if (!(Test-Path -LiteralPath $java)) { $java = (Get-Command java.exe -ErrorAction Stop).Source }
$signed = Join-Path ([IO.Path]::GetTempPath()) ('Lunora-'+[guid]::NewGuid()+'.apk')
$env:LUNORA_LOCAL_STORE_PASS = (Import-Clixml -LiteralPath $credential).GetNetworkCredential().Password
try {
    & $java -jar $signer sign --ks $key --ks-key-alias mobile --ks-pass env:LUNORA_LOCAL_STORE_PASS --v1-signing-enabled false --v2-signing-enabled true --v3-signing-enabled true --v4-signing-enabled false --out $signed $base
    if ($LASTEXITCODE -ne 0) { throw 'Signing failed' }
    $certs = & $java -jar $signer verify --print-certs $signed
    if ($LASTEXITCODE -ne 0) { throw 'Invalid APK signature' }
    $expected = (Get-Content -LiteralPath (Join-Path $PSScriptRoot 'signing.sha256') -Raw).Trim()
    if (!($certs -match ('certificate SHA-256 digest: '+[regex]::Escape($expected)+'$'))) { throw 'To inny klucz niz w poprzednim wydaniu.' }
    $manifest = Join-Path $project 'distribution\android\current.json'
    & py -3 (Join-Path $PSScriptRoot 'assemble-signed.py') prepare $manifest $base $signed $RunId $Version
    if ($LASTEXITCODE -ne 0) { throw 'APK payload check failed' }
    Write-Host 'Gotowy publiczny podpis w distribution/android. Zatwierdz oba pliki razem, aby opublikowac wydanie.'
} finally {
    Remove-Item Env:LUNORA_LOCAL_STORE_PASS -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath $signed) { Remove-Item -LiteralPath $signed }
}
