$ErrorActionPreference = 'Stop'
function Locate([string]$name, [string[]]$paths) {
    $cmd = Get-Command $name -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($cmd) { return $cmd.Source }
    foreach ($path in $paths) { if ($path -and (Test-Path -LiteralPath $path -PathType Leaf)) { return $path } }
    throw "Brak $name. Zainstaluj Android Studio i Android SDK Platform-Tools."
}
function Run([string]$tool, [string[]]$arguments) {
    & $tool @arguments
    if ($LASTEXITCODE -ne 0) { throw "Polecenie $([IO.Path]::GetFileName($tool)) nie powiodlo sie." }
}
try {
    $adb = Locate 'adb.exe' @("$env:LOCALAPPDATA\Android\Sdk\platform-tools\adb.exe","$env:ANDROID_HOME\platform-tools\adb.exe")
    Run $adb @('get-state')
    $mobile = 'pl.bigp.player.mobile'
    $existing = @()
    foreach ($pkg in 'pl.bigp.player.parallel','pl.bigp.player') {
        & $adb shell "run-as $pkg test -d 'app_webview/Default/Local Storage' 2>/dev/null || run-as $pkg test -d app_webview/Default/IndexedDB 2>/dev/null"
        if ($LASTEXITCODE -eq 0) { $existing += $pkg }
    }
    & $adb shell "run-as $mobile test -d app_webview/Default 2>/dev/null"
    $hasProfile = ($LASTEXITCODE -eq 0)
    $source = $null
    if (!$hasProfile -and $existing.Count -gt 0) {
        $source = $existing[0]
        if ($existing.Count -gt 1) {
            Write-Host 'Z ktorej aplikacji skopiowac playlisty? 1 = Lunora 2.0.2 (USB), 2 = Lunora, 0 = zakoncz.'
            switch (Read-Host 'Wybor') { '1' {} '2' { $source = $existing[1] } default { exit 1 } }
        }
    }
    $official = Join-Path $PSScriptRoot 'Lunora.apk'
    if (Test-Path -LiteralPath $official -PathType Leaf) {
        $installApk = $official
    } else {
        $java = Locate 'java.exe' @("$env:JAVA_HOME\bin\java.exe","$env:ProgramFiles\Android\Android Studio\jbr\bin\java.exe")
        $keytool = Locate 'keytool.exe' @((Join-Path (Split-Path $java) 'keytool.exe'),"$env:JAVA_HOME\bin\keytool.exe","$env:ProgramFiles\Android\Android Studio\jbr\bin\keytool.exe")
        # Keep one private signing identity on this PC so later USB updates work in place.
        $keyDir = Join-Path $env:LOCALAPPDATA 'Lunora\AndroidSigning'
        [void][IO.Directory]::CreateDirectory($keyDir)
        $key = Join-Path $keyDir 'mobile.p12'
        $credentials = Join-Path $keyDir 'mobile.credential'
        if (!(Test-Path -LiteralPath $credentials)) {
            if (Test-Path -LiteralPath $key) { throw 'Brak pliku z haslem do istniejacego klucza Lunory.' }
            $bytes = New-Object byte[] 32
            $rng = [Security.Cryptography.RandomNumberGenerator]::Create()
            try { $rng.GetBytes($bytes) } finally { $rng.Dispose() }
            $secure = ConvertTo-SecureString ([Convert]::ToBase64String($bytes)) -AsPlainText -Force
            [pscredential]::new('Lunora',$secure) | Export-Clixml -LiteralPath $credentials
        }
        $env:LUNORA_ANDROID_SIGN_PASS = (Import-Clixml -LiteralPath $credentials).GetNetworkCredential().Password
        if (!(Test-Path -LiteralPath $key)) {
            Run $keytool @('-genkeypair','-keystore',$key,'-storetype','PKCS12','-storepass:env','LUNORA_ANDROID_SIGN_PASS','-alias','mobile','-keyalg','RSA','-keysize','3072','-validity','10000','-dname','CN=Lunora Mobile')
        }
        $unsigned = Join-Path $PSScriptRoot 'Lunora-Mobile.apk'
        $signer = Join-Path $PSScriptRoot 'apksigner.jar'
        $tempApk = Join-Path ([IO.Path]::GetTempPath()) ('Lunora-'+[guid]::NewGuid()+'.apk')
        Run $java @('-jar',$signer,'sign','--ks',$key,'--ks-key-alias','mobile','--ks-pass','env:LUNORA_ANDROID_SIGN_PASS','--v4-signing-enabled','false','--out',$tempApk,$unsigned)
        Run $java @('-jar',$signer,'verify',$tempApk)
        $installApk = $tempApk
    }
    Run $adb @('install','-r',$installApk)
    if ($source) {
        $helper = '/data/local/tmp/lunora-' + [guid]::NewGuid().ToString('N') + '.sh'
        Run $adb @('push',(Join-Path $PSScriptRoot 'copy-library.sh'),$helper)
        try { Run $adb @('shell','sh',$helper,$source) }
        finally { & $adb shell rm -f $helper | Out-Null }
    }
    Run $adb @('shell','am','start','-n',"$mobile/pl.bigp.player.MainActivity")
    Write-Host 'Gotowe. Otworz na telefonie Lunora Mobile.'
    if (!(Test-Path -LiteralPath $official)) { Write-Host 'Aby kolejne APK pobierac z GitHuba bez kabla, uruchom raz Wlacz-aktualizacje-GitHub.cmd.' }
} catch {
    Write-Host $_.Exception.Message
    exit 1
} finally {
    Remove-Item Env:LUNORA_ANDROID_SIGN_PASS -ErrorAction SilentlyContinue
    if ($tempApk -and (Test-Path -LiteralPath $tempApk)) { Remove-Item -LiteralPath $tempApk }
}
