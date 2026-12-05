param([Parameter(Mandatory)][string]$App)
$ErrorActionPreference='Stop'
if($env:GITHUB_ACTIONS -ne 'true'){throw 'Use a fresh CI runner for this sample.'}
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,System.Windows.Forms
$library=Join-Path $env:LOCALAPPDATA 'Lunora'
$null=New-Item $library -ItemType Directory -Force
$store=Join-Path $library 'library.json'
if(Test-Path $store){throw 'Expected an empty test profile.'}
@{ Playlists=@(@{Name='Cardio';Songs=@(@{Id='343609555';Name='The Following';Artist='The 80m'},@{Id='583011102';Name='Mezzo Valzer';Artist='Giovanni Sarani'})}) } | ConvertTo-Json -Depth 6 | Set-Content $store -Encoding utf8
function Find-Id($root,$id) {
  $root.FindFirst([Windows.Automation.TreeScope]::Descendants,[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::AutomationIdProperty,$id))
}
function Invoke-Control($el){$el.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()}
function Enter-First($list){
  $row=$list.FindFirst([Windows.Automation.TreeScope]::Children,[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ControlTypeProperty,[Windows.Automation.ControlType]::ListItem))
  if(!$row){throw 'Missing list item'}
  $row.GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Select()
  $row.SetFocus()
  [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
}
$proc=Start-Process $App -PassThru
$ids=[Collections.Generic.HashSet[int]]::new()
$null=$ids.Add($proc.Id)
$counter='LunoraDesktopTraffic'
$etl=Join-Path $env:RUNNER_TEMP 'lunora-play.etl'
try {
  $deadline=(Get-Date).AddSeconds(35)
  do {Start-Sleep -Milliseconds 200;$proc.Refresh()} until($proc.MainWindowHandle -ne 0 -or (Get-Date) -gt $deadline)
  $root=[Windows.Automation.AutomationElement]::FromHandle($proc.MainWindowHandle)
  & logman start $counter -p 'Microsoft-Windows-Kernel-Network' 0xffffffffffffffff 5 -bs 64 -o $etl -ets
  if($LASTEXITCODE -ne 0){throw 'ETW network capture failed to start'}
  try {
    Invoke-Control (Find-Id $root 'LibraryTab')
    Start-Sleep -Milliseconds 200
    Enter-First (Find-Id $root 'Shelf')
    Start-Sleep -Milliseconds 300
    $tracks=Find-Id $root 'Tracks'
    $clock=Find-Id $root 'Clock'
    $title=Find-Id $root 'MiniTitle'
    $next=Find-Id $root 'Next'
    $seek=(Find-Id $root 'Seek').GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern)
    $toggle=Find-Id $root 'Toggle'
    foreach($part in 0,1){
      $sw=[Diagnostics.Stopwatch]::StartNew()
      if($part -eq 0){Enter-First $tracks}else{Invoke-Control $next}
      $expected=@('The Following','Mezzo Valzer')[$part]
      $started=$false;$decoded=$false;$firstProgress=$false;$playing=$false
      while($sw.Elapsed.TotalSeconds -lt 100){
        Get-Process -Name 'yt-dlp' -ErrorAction SilentlyContinue | ForEach-Object {$null=$ids.Add($_.Id)}
        $stamp=$clock.Current.Name
        if($title.Current.Name -eq $expected -and $stamp -match '^0:(\d\d) / '){
          $sec=[int]$Matches[1]
          if(!$playing -and $toggle.Current.ItemStatus -eq 'Odtwarzanie'){Write-Output "TRACK $part playing_ui_ms=$($sw.ElapsedMilliseconds)";$playing=$true}
          if(!$firstProgress -and $seek.Current.Value -gt 0 -and $sec -le 3){Write-Output "TRACK $part first_ui_progress_ms=$($sw.ElapsedMilliseconds)";$firstProgress=$true}
          if($sec -ge 1 -and $sec -le 3 -and !$started){Write-Output "TRACK $part first_visible_second_ms=$($sw.ElapsedMilliseconds)";$started=$true}
          if($started -and $sec -ge 30){$decoded=$true;break}
        }
        Start-Sleep -Milliseconds 130
      }
      if(!$decoded){throw "Playback failed: $expected $stamp $((Find-Id $root 'Status').Current.Name)"}
    }
    $proc.Refresh();Write-Output "APP_WORKING_SET_MIB=$([Math]::Round($proc.WorkingSet64/1MB,1))"
  } finally { & logman stop $counter -ets }
  [long]$rx=0;[long]$tx=0
  foreach($e in Get-WinEvent -Path $etl -Oldest){
    if($e.Id -notin 10,11,26,27,42,43,58,59 -or $e.Properties.Count -lt 2){continue}
    if(!$ids.Contains([int]$e.Properties[0].Value)){continue}
    if($e.Id -in 11,27,43,59){$rx += [long]$e.Properties[1].Value}else{$tx += [long]$e.Properties[1].Value}
  }
  Write-Output "APP_NETWORK rx=$rx tx=$tx"
  if($rx -lt 100000){throw 'Network capture returned incomplete data'}
} finally {if(!$proc.HasExited){$null=$proc.CloseMainWindow();if(!$proc.WaitForExit(6000)){$proc.Kill()}}}
