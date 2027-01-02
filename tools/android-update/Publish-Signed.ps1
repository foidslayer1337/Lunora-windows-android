# Signs the newest tested Android build with the owner's key and publishes it.
# Run it on the computer with the key. It needs GitHub CLI signed in (gh auth login), Java and Python 3.
# Only the public signature is uploaded. The key and its password stay on this computer.
param([Parameter(Mandatory)][string]$KeyDirectory)
$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$repo = 'foidslayer1337/Lunora-windows-android'
$work = Join-Path ([IO.Path]::GetTempPath()) ('Lunora-publish-' + [guid]::NewGuid())
[void](New-Item $work -ItemType Directory)
function Gh([string[]]$arguments) {
    $out = & gh.exe @arguments
    if ($LASTEXITCODE -ne 0) { throw "gh $($arguments[0]) $($arguments[1]) nie powiodlo sie." }
    $out
}
function Send([string]$path, [string]$method, $body) {
    $file = Join-Path $work 'body.json'
    [IO.File]::WriteAllText($file, ($body | ConvertTo-Json -Depth 6 -Compress))
    (Gh @('api', "repos/$repo/git/$path", '-X', $method, '--input', $file)) -join "`n" | ConvertFrom-Json
}
try {
    if (!(Get-Command gh.exe -ErrorAction SilentlyContinue)) { throw 'Brak GitHub CLI. Zainstaluj: winget install GitHub.cli' }
    $run = (Gh @('api', "repos/$repo/actions/workflows/android.yml/runs?branch=main&status=success&per_page=1")) -join "`n" | ConvertFrom-Json
    $run = @($run.workflow_runs)[0]
    if (!$run) { throw 'Nie ma gotowej, przetestowanej wersji.' }
    $head = ((Gh @('api', "repos/$repo/git/ref/heads/main")) -join "`n" | ConvertFrom-Json).object.sha

    # The scripts and the version come from the very commit that was tested.
    $zip = Join-Path $work 'source.zip'
    Invoke-WebRequest "https://codeload.github.com/$repo/zip/$($run.head_sha)" -OutFile $zip -UseBasicParsing
    Expand-Archive -LiteralPath $zip -DestinationPath (Join-Path $work 'source')
    $source = (Get-ChildItem (Join-Path $work 'source') -Directory)[0].FullName
    $gradle = Get-Content -Raw (Join-Path $source 'app\build.gradle')
    if ($gradle -notmatch "versionName '([0-9.]+)'") { throw 'Nie znam numeru wersji.' }
    $version = $Matches[1]
    Write-Host "Podpisuje wersje $version"

    $build = Join-Path $work 'build'
    [void](Gh @('run', 'download', "$($run.id)", '-R', $repo, '-n', 'Lunora-Android', '-D', $build))
    $template = Join-Path $work 'usb'
    Expand-Archive -LiteralPath (Join-Path $build 'Lunora-Android-USB.zip') -DestinationPath $template
    & (Join-Path $source 'tools\android-update\Sign-Verified.ps1') -TemplateDirectory $template -RunId $run.id -Version $version -KeyDirectory $KeyDirectory

    # Both files go up in one commit, so that the release never sees half of them.
    $tree = foreach ($name in 'current.json', 'signed.patch') {
        $bytes = [IO.File]::ReadAllBytes((Join-Path $source "distribution\android\$name"))
        $blob = Send 'blobs' 'POST' @{content = [Convert]::ToBase64String($bytes); encoding = 'base64'}
        @{path = "distribution/android/$name"; mode = '100644'; type = 'blob'; sha = $blob.sha}
    }
    $base = ((Gh @('api', "repos/$repo/git/commits/$head")) -join "`n" | ConvertFrom-Json).tree.sha
    $new = Send 'trees' 'POST' @{base_tree = $base; tree = @($tree)}
    $commit = Send 'commits' 'POST' @{message = "Publish the owner signature of Android $version"; tree = $new.sha; parents = @($head)}
    [void](Send 'refs/heads/main' 'PATCH' @{sha = $commit.sha; force = $false})
    Write-Host "Gotowe. Za okolo 2 minuty: https://github.com/$repo/releases/tag/android-v$version"
} finally { Remove-Item -LiteralPath $work -Recurse -Force }
