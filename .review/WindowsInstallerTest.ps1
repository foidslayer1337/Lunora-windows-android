$ErrorActionPreference='Stop'
$root=(Get-Location).Path
$stubDir=New-Item -ItemType Directory -Path (Join-Path $env:RUNNER_TEMP 'lunora-adb-fixture')
$src=@'
using System;
using System.IO;
public static class Adb {
 public static int Main(string[] a) {
    if (a[0]=="get-state") {Console.WriteLine("device"); return 0;}
    if (a[0]=="shell" && a.Length==2) return 1;
    if (a[0]=="install") File.Copy(a[2], Environment.GetEnvironmentVariable("LUNORA_TEST_SIGNED"),true);
    return 0;
 }
}
'@
Add-Type -TypeDefinition $src -OutputAssembly (Join-Path $stubDir 'adb.exe') -OutputType ConsoleApplication
$env:PATH="$stubDir;$env:PATH"
$env:LUNORA_TEST_SIGNED=Join-Path $stubDir 'fixture.apk'
$env:LOCALAPPDATA=Join-Path $stubDir 'profile'
$signer=Join-Path $root 'usb/apksigner.jar'
$first=''
foreach($attempt in 1,2){
  & powershell.exe -NoProfile -File ./usb/Install.ps1
  if ($LASTEXITCODE -ne 0) {throw 'Windows installer failed'}
  $info=(& java -jar $signer verify --print-certs $env:LUNORA_TEST_SIGNED | Select-String 'certificate SHA-256 digest:')
  if($LASTEXITCODE -ne 0 -or !$info){throw 'Missing signer'}
  if($first -and $first -ne $info.ToString()){throw 'USB update changed the signer'}
  $first=$info.ToString()
}
Write-Output 'PASS Windows USB installer signed and verified twice with the same local identity.'
