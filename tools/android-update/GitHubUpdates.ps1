param([string]$KeyDirectory)
$ErrorActionPreference = 'Stop'
$repository = 'foidslayer1337/bigp-player'
try {
    $cli = Get-Command gh.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if (!$cli) {
        Write-Host 'Ten krok wymaga oficjalnego GitHub CLI dla Windows.'
        if ((Read-Host 'Zainstalowac GitHub CLI przez winget? Wpisz TAK') -ne 'TAK') { exit 0 }
        & winget.exe install --id GitHub.cli --exact --source winget
        if ($LASTEXITCODE -ne 0) { throw 'Zainstaluj GitHub CLI z https://cli.github.com/ i ponownie uruchom ten plik.' }
        $gh = Join-Path $env:ProgramFiles 'GitHub CLI\gh.exe'
        if (!(Test-Path -LiteralPath $gh)) { throw 'Otworz ponownie Wlacz-aktualizacje-GitHub.cmd, aby uzyc GitHub CLI.' }
    } else { $gh=$cli.Source }
    $dir = if ($KeyDirectory) { $KeyDirectory } else { Join-Path $env:LOCALAPPDATA 'Lunora\AndroidSigning' }
    $key = Join-Path $dir 'mobile.p12'
    $credentials = Join-Path $dir 'mobile.credential'
    if (!(Test-Path -LiteralPath $key) -or !(Test-Path -LiteralPath $credentials)) {
        throw 'Najpierw uruchom Instaluj-Lunore.cmd na tym komputerze.'
    }
    & $gh auth status --hostname github.com
    if ($LASTEXITCODE -ne 0) {
        & $gh auth login --hostname github.com --web --git-protocol https
        if ($LASTEXITCODE -ne 0) { throw 'Logowanie do GitHuba zostalo przerwane.' }
    }
    $names = @(& $gh secret list --repo $repository --json name --jq '.[].name')
    if ($LASTEXITCODE -ne 0) { throw 'Konto musi miec dostep do sekretow Actions w prywatnym repozytorium.' }
    if ($names -notcontains 'LUNORA_ANDROID_SIGNING') {
        Write-Host "Ten krok zapisze klucz aktualizacji z tego komputera jako zaszyfrowany sekret GitHub Actions w $repository."
        if ((Read-Host 'Wpisz TAK, aby wlaczyc podpisywanie APK') -ne 'TAK') { exit 0 }
        $json = @{
            p12 = [Convert]::ToBase64String([IO.File]::ReadAllBytes($key))
            password = (Import-Clixml -LiteralPath $credentials).GetNetworkCredential().Password
        } | ConvertTo-Json -Compress
        $json | & $gh secret set LUNORA_ANDROID_SIGNING --repo $repository
        if ($LASTEXITCODE -ne 0) { throw 'Nie udalo sie zapisac sekretu podpisu.' }
        $json = $null
    } else { Write-Host 'Repozytorium ma juz klucz. Zachowano istniejacy podpis.' }
    & $gh workflow run android.yml --repo $repository --ref main
    if ($LASTEXITCODE -ne 0) { throw 'Nie udalo sie uruchomic budowania APK.' }
    Write-Host "GitHub buduje aktualizacje. Po ukonczeniu pojawi sie tutaj: https://github.com/$repository/releases/latest"
} catch { Write-Host $_.Exception.Message; exit 1 }
