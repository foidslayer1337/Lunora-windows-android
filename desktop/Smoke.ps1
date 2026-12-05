param([Parameter(Mandatory)][string]$App)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$fixtureDir = Join-Path $env:RUNNER_TEMP ('lunora-test-' + [guid]::NewGuid())
New-Item $fixtureDir -ItemType Directory | Out-Null
function Write-Tone([string]$name, [int]$seconds) {
    $file = Join-Path $fixtureDir ($name + '.wav')
    $rate = 16000
    $samples = $rate * $seconds
    $writer = [IO.BinaryWriter]::new([IO.File]::Create($file))
    try {
        $writer.Write([Text.Encoding]::ASCII.GetBytes('RIFF'))
        $writer.Write([int](36 + 2 * $samples))
        $writer.Write([Text.Encoding]::ASCII.GetBytes('WAVEfmt '))
        $writer.Write([int]16)
        $writer.Write([int16]1)
        $writer.Write([int16]1)
        $writer.Write([int]$rate)
        $writer.Write([int]($rate * 2))
        $writer.Write([int16]2)
        $writer.Write([int16]16)
        $writer.Write([Text.Encoding]::ASCII.GetBytes('data'))
        $writer.Write([int](2 * $samples))
        for ($i=0; $i -lt $samples; $i++) { $writer.Write([int16](4800*[Math]::Sin($i*2*[Math]::PI*440/$rate))) }
    } finally { $writer.Dispose() }
    return $file
}
function Find-Control($root, [string]$id) {
    $cond = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::AutomationIdProperty,$id)
    return $root.FindFirst([Windows.Automation.TreeScope]::Descendants,$cond)
}
$first = Write-Tone 'First' 8
$second = Write-Tone 'Second' 30
$process = Start-Process $App -ArgumentList ('"{0}" "{1}"' -f $first,$second) -PassThru
try {
    $deadline = (Get-Date).AddSeconds(65)
    $localRam = 0
    $advanced = $false
    do {
        Start-Sleep -Milliseconds 350
        $process.Refresh()
        if ($process.HasExited) { throw "Player exited with $($process.ExitCode)." }
        if ($process.MainWindowHandle -eq 0) { continue }
        $root = [Windows.Automation.AutomationElement]::FromHandle($process.MainWindowHandle)
        $title = Find-Control $root 'MiniTitle'
        $clock = Find-Control $root 'Clock'
        if (!$title -or !$clock) { continue }
        if ($title.Current.Name -eq 'Second' -and $clock.Current.Name -match '^0:0[2-9] / 0:30') {
            $localRam = [Math]::Round($process.WorkingSet64/1MB,1)
            $advanced = $true
            break
        }
    } while ((Get-Date) -lt $deadline)
    if (!$advanced) { throw "No advancing second track. Title=$($title.Current.Name) clock=$($clock.Current.Name) status=$((Find-Control $root 'Status').Current.Name)" }
    Write-Output "PASS local queue advanced and decoded second track; working set $localRam MiB."
    function Click-Id([string]$id) {
        $el=Find-Control $root $id
        if(!$el -or !$el.Current.IsEnabled){throw "Unavailable button: $id"}
        $el.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    }
    function Wait-Until([scriptblock]$condition,[string]$message) {
        $end=(Get-Date).AddSeconds(10)
        do { if(& $condition){return}; Start-Sleep -Milliseconds 120 } while ((Get-Date) -lt $end)
        throw $message
    }
    Click-Id 'Toggle'
    Wait-Until { (Find-Control $root 'Toggle').Current.Name -eq 'Odtwórz' } 'Pause button did not switch state'
    $slider=Find-Control $root 'Seek'
    $slider.GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern).SetValue(400)
    Wait-Until { (Find-Control $root 'Clock').Current.Name -match '^0:1[12] /' } 'Seek did not move the decoder'
    Click-Id 'Toggle'
    Wait-Until { (Find-Control $root 'Clock').Current.Name -match '^0:1[3-6] /' } 'Playback failed to resume after seeking'
    Click-Id 'Prev'
    Wait-Until { (Find-Control $root 'MiniTitle').Current.Name -eq 'First' } 'Previous selected the wrong track'
    Click-Id 'Next'
    Wait-Until { (Find-Control $root 'MiniTitle').Current.Name -eq 'Second' } 'Next selected the wrong track'
    $volume=(Find-Control $root 'Volume').GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern)
    $before=$volume.Current.Value
    Click-Id 'Mute'
    Wait-Until { $volume.Current.Value -eq 0 } 'Mute did not silence the player'
    Click-Id 'Mute'
    Wait-Until { $volume.Current.Value -eq $before } 'Unmute did not restore the volume'
    Click-Id 'PlayerTab'
    $eq=Find-Control $root 'EqOn'
    $switch=$eq.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)
    $state=$switch.Current.ToggleState
    $switch.Toggle()
    Wait-Until { $switch.Current.ToggleState -ne $state } 'Equalizer switch did not change'
    Click-Id 'LibraryTab'
    Click-Id 'SearchTab'
    Click-Id 'RowPlay'
    Wait-Until { (Find-Control $root 'MiniTitle').Current.Name -eq 'First' } 'The play button on the first row did not start its track'
    Click-Id 'RowOptions'
    $itemName=[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty,'Dodaj do playlisty')
    $itemType=[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ControlTypeProperty,[Windows.Automation.ControlType]::MenuItem)
    $item=[Windows.Automation.AndCondition]::new($itemName,$itemType)
    $appWindows=[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ProcessIdProperty,$process.Id)
    Wait-Until {
        foreach($window in [Windows.Automation.AutomationElement]::RootElement.FindAll([Windows.Automation.TreeScope]::Children,$appWindows)){
            if($window.FindFirst([Windows.Automation.TreeScope]::Descendants,$item)){return $true}
        }
        return $false
    } 'The track options did not open a playlist menu'
    Add-Type -AssemblyName System.Windows.Forms
    [System.Windows.Forms.SendKeys]::SendWait('{ESC}')
    Write-Output 'PASS pause, seek, resume, previous/next, row actions, navigation and equalizer.'
    # Try the public catalogue separately from deterministic offline playback.
    $box = Find-Control $root 'Query'
    $box.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue('Professor Kliq')
    $button = Find-Control $root 'RunSearch'
    $button.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    $deadline = (Get-Date).AddSeconds(60)
    do {
        Start-Sleep -Milliseconds 600
        $results = Find-Control $root 'Results'
        $listKind = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ControlTypeProperty,[Windows.Automation.ControlType]::ListItem)
        $rows = $results.FindAll([Windows.Automation.TreeScope]::Children,$listKind)
        if ($rows.Count -gt 2) { break }
    } while ((Get-Date) -lt $deadline)
    if ($rows.Count -le 2) { Write-Warning "Live catalogue unavailable: $((Find-Control $root 'Status').Current.Name)"; return }
    $expectedName=(Find-Control $rows[0] 'TrackName').Current.Name
    if(!$expectedName){throw 'Missing title on the first search result'}
    $rows[0].GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Select()
    $rows[0].SetFocus()
    [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
    $deadline = (Get-Date).AddSeconds(55)
    do {
        Start-Sleep -Milliseconds 500
        $name = (Find-Control $root 'MiniTitle').Current.Name
        $stamp = (Find-Control $root 'Clock').Current.Name
        if ($name -eq $expectedName -and $stamp -match '^0:0[2-9] / ') {
            $process.Refresh()
            Write-Output "PASS SoundCloud playback; steady application working set $([Math]::Round($process.WorkingSet64/1MB,1)) MiB."
            return
        }
    } while ((Get-Date) -lt $deadline)
    throw "Live track did not start: $expectedName. $((Find-Control $root 'Status').Current.Name)"
} finally {
    if (!$process.HasExited) { [void]$process.CloseMainWindow(); if (!$process.WaitForExit(6000)) { $process.Kill() } }
}
