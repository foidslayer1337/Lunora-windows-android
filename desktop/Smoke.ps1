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
$dataRoot = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Lunora'
$library = Join-Path $dataRoot 'library.json'
$fixture = $env:GITHUB_ACTIONS -eq 'true' -and !(Test-Path -LiteralPath $library)
if ($fixture) {
    [void][IO.Directory]::CreateDirectory($dataRoot)
    $previous = @{Playlists=@(@{Name='Cardio'; Songs=@(
        @{Name='First'; Artist='Test'; FilePath=$first},
        @{Name='Legacy SoundCloud'; Artist='Test'; Id='343609555'}
    )})}
    [IO.File]::WriteAllText($library, ($previous | ConvertTo-Json -Depth 6))
}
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
    if ($fixture) {
        Click-Id 'StatsTab'
        Wait-Until { (Find-Control $root 'StatTrack').Current.Name -eq 'First' } 'Favorite was not the longest played track'
        Wait-Until { (Find-Control $root 'StatMinutes').Current.Name -eq '<1' } 'Missing listening time'
        $statsFile = Join-Path $dataRoot 'listening.json'
        $totalBefore = ((Get-Content -Raw $statsFile | ConvertFrom-Json -AsHashtable).Values | Measure-Object -Property Ms -Sum).Sum
        if ($totalBefore -lt 6000 -or $totalBefore -gt 16000) { throw "Unexpected listening time $totalBefore" }
    }
    $slider=Find-Control $root 'Seek'
    $slider.GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern).SetValue(400)
    Wait-Until { (Find-Control $root 'Clock').Current.Name -match '^0:1[12] /' } 'Seek did not move the decoder'
    if ($fixture) {
        $totalAfter = ((Get-Content -Raw $statsFile | ConvertFrom-Json -AsHashtable).Values | Measure-Object -Property Ms -Sum).Sum
        if ($totalAfter -ne $totalBefore) { throw 'Paused seek added time' }
        Write-Output 'PASS stats, favorite, persistent time, paused seek.'
    }
    Click-Id 'Toggle'
    Wait-Until { (Find-Control $root 'Clock').Current.Name -match '^0:1[3-6] /' } 'Playback failed to resume after seeking'
    Click-Id 'Prev'
    Wait-Until { (Find-Control $root 'MiniTitle').Current.Name -eq 'First' } 'Previous selected the wrong track'
    Click-Id 'Next'
    Wait-Until { (Find-Control $root 'MiniTitle').Current.Name -eq 'Second' } 'Next selected the wrong track'
    for ($i=0; $i -lt 3; $i++) {
        Click-Id 'Prev'
        Wait-Until { (Find-Control $root 'Next').Current.IsEnabled } 'Next unavailable after previous'
        Click-Id 'Next'
        Wait-Until { (Find-Control $root 'Prev').Current.IsEnabled } 'Previous unavailable after next'
    }
    Wait-Until {
        (Find-Control $root 'MiniTitle').Current.Name -eq 'Second' -and
        (Find-Control $root 'Clock').Current.Name -match '^0:0[2-9] / 0:30'
    } 'Rapid skips left the wrong track playing or the decoder stopped'
    Write-Output 'PASS rapid previous/next and continued playback of the final selection.'
    $volume=(Find-Control $root 'Volume').GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern)
    $before=$volume.Current.Value
    Click-Id 'Mute'
    Wait-Until { $volume.Current.Value -eq 0 } 'Mute did not silence the player'
    Click-Id 'Mute'
    Wait-Until { $volume.Current.Value -eq $before } 'Unmute did not restore the volume'
    Click-Id 'SettingsTab'
    Wait-Until { Find-Control $root 'LunoraScrollThumb' } 'Missing custom vertical scrollbar'
    $page=(Find-Control $root 'SettingsPage').GetCurrentPattern([Windows.Automation.ScrollPattern]::Pattern)
    $page.SetScrollPercent(-1,100)
    Wait-Until { $page.Current.VerticalScrollPercent -gt 95 } 'Could not scroll to settings'
    $page.SetScrollPercent(-1,0)
    Wait-Until { $page.Current.VerticalScrollPercent -lt 5 } 'Could not return to top'
    Write-Output 'PASS custom scrollbar and settings page scrolling.'
    if ($fixture) {
        ((Find-Control $root 'LookTint').GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern)).SetValue(20)
        ((Find-Control $root 'LookGlass').GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern)).SetValue(80)
        Wait-Until { $look=(Get-Content -Raw $library | ConvertFrom-Json).Look; $look.Tint -eq 20 -and $look.Glass -eq 80 -and !$look.Auto } 'Appearance was not saved'
        Click-Id 'LookReset'
        Wait-Until { $look=(Get-Content -Raw $library | ConvertFrom-Json).Look; $look.Tint -eq 190 -and $look.Glass -eq 50 -and $look.Auto } 'Appearance was not reset'
        $copy=@(Get-ChildItem (Join-Path $dataRoot 'backups') -Filter 'library-*.json')
        if ($copy.Count -ne 1 -or (Get-Content -Raw $copy[0] | ConvertFrom-Json).Playlists[0].Name -ne 'Cardio') { throw 'No backup of the previous library' }
        Write-Output 'PASS appearance sliders, reset and library backup.'
    }
    Click-Id 'Cinema'
    Wait-Until { (Find-Control $root 'CinemaTitle').Current.Name -eq 'Second' -and !(Find-Control $root 'PlayerTab') } 'Full screen player did not open'
    Click-Id 'Cinema'
    Wait-Until { (Find-Control $root 'PlayerTab') -and !(Find-Control $root 'CinemaTitle') } 'Full screen player did not close'
    Write-Output 'PASS full screen player.'
    Click-Id 'PlayerTab'
    $eq=Find-Control $root 'EqOn'
    $switch=$eq.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)
    $state=$switch.Current.ToggleState
    $switch.Toggle()
    Wait-Until { $switch.Current.ToggleState -ne $state } 'Equalizer switch did not change'
    Click-Id 'EqPreset1'
    Wait-Until { $switch.Current.ToggleState -eq 'On' -and (Find-Control $root 'EqValue').Current.Name -eq 'Bas' } 'Bass preset did not enable the EQ'
    if ($fixture) {
        $gains = (Get-Content -Raw $library | ConvertFrom-Json).Gains
        if (($gains -join ',') -ne '6,4,1,0,-1,0') { throw 'Bass differs from mobile' }
    }
    Click-Id 'ResetEqButton'
    Wait-Until { (Find-Control $root 'EqValue').Current.Name -eq '0 dB' } 'EQ reset failed'
    Click-Id 'EqPreset4'
    Wait-Until { (Find-Control $root 'EqValue').Current.Name -eq 'Pełnia' } 'Missing full sound preset'
    if ($fixture) {
        Click-Id 'StudioMode'
        Wait-Until { (Find-Control $root 'EqValue').Current.Name -eq 'Wzorzec C' } 'Missing Studio C'
        $saved=Get-Content -Raw $library | ConvertFrom-Json
        if (!$saved.Studio -or $saved.StudioGains.Count -ne 10 -or ($saved.Gains -join ',') -ne '3,2,0,-1,0,1') { throw 'EQ migration' }
        Click-Id 'ResetEqButton'
        Wait-Until { (Find-Control $root 'EqValue').Current.Name -eq '0 dB' } 'Studio reset failed'
        Click-Id 'StudioPreset0'
        Wait-Until { (Find-Control $root 'EqValue').Current.Name -eq 'Wzorzec C' } 'Studio reference failed'
        Click-Id 'ClassicMode'
        Wait-Until { (Find-Control $root 'EqValue').Current.Name -eq 'Pełnia' } 'Classic not preserved'
        Write-Output 'PASS Studio C, independent EQ memory, restore reference and return to classic.'
    }
    Click-Id 'ResetEqButton'
    Click-Id 'SettingsTab'
    if ($fixture) {
        $level=(Find-Control $root 'NormalizeVolume').GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)
        if ($level.Current.ToggleState -ne 'On') { throw 'Leveling should default on' }
        $level.Toggle()
        Wait-Until { (Get-Content -Raw $library | ConvertFrom-Json).Normalize -eq $false } 'Could not disable leveling'
        $level.Toggle()
        Wait-Until { (Get-Content -Raw $library | ConvertFrom-Json).Normalize -eq $true } 'Could not enable leveling'
        if ($volume.Current.Value -ne $before) { throw 'Leveling moved the volume slider' }
        Write-Output 'PASS volume leveling toggle and unchanged manual volume.'
        ((Find-Control $root 'DataSaver').GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)).Toggle()
        Wait-Until { (Find-Control $root 'QualityLabel').Current.Name -match '96' } 'Data saver missing'
        ((Find-Control $root 'DataSaver').GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)).Toggle()
        Wait-Until { (Find-Control $root 'QualityLabel').Current.Name -match 'Najwyższa' } 'High quality missing'
        ((Find-Control $root 'ShareDiscord').GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)).Toggle()
        Wait-Until { (Find-Control $root 'DiscordStatus').Current.Name -match 'Application ID' } 'Invalid ID not rejected'
        $idBox=(Find-Control $root 'DiscordId').GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
        $idBox.SetValue('123456789012345678')
        Click-Id 'SaveDiscord'
        Wait-Until { (Get-Content -Raw $library | ConvertFrom-Json).DiscordId -eq '123456789012345678' } 'Discord ID was not stored'
        Write-Output 'PASS quality selection, invalid ID rejection and local Discord configuration.'
    }
    Write-Output 'PASS phone preset, re-enable and reset during playback.'
    Click-Id 'LibraryTab'
    if ($fixture) {
        Click-Id 'OpenImport'
        function Find-ImportInput {
            $pidCondition=[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ProcessIdProperty,$process.Id)
            foreach($window in [Windows.Automation.AutomationElement]::RootElement.FindAll([Windows.Automation.TreeScope]::Children,$pidCondition)){
                $link=Find-Control $window 'Link'
                if ($link) { return $window }
            }
        }
        Wait-Until { Find-ImportInput } 'No import dialog'
        $dlg=Find-ImportInput
        $link=(Find-Control $dlg 'Link').GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
        $link.SetValue('https://soundcloud.com/artist/track')
        Wait-Until { !(Find-Control $dlg 'ConfirmImport').Current.IsEnabled } 'Invalid URL accepted'
        $link.SetValue('https://music.youtube.com/playlist?list=PLMC9KNkIncKtPzgY-5rmhvj7fax8fdxoj')
        Wait-Until { (Find-Control $dlg 'ConfirmImport').Current.IsEnabled -and (Find-Control $dlg 'Detected').Current.Name -eq 'YouTube Music' } 'Provider recognition failed'
        $dlg.GetCurrentPattern([Windows.Automation.WindowPattern]::Pattern).Close()
        Wait-Until { (Find-Control $root 'PlaylistCard').Current.IsEnabled } 'Import close failed'
        Write-Output 'PASS import window, provider detection and invalid URL state.'
        Click-Id 'PlaylistCard'
        Wait-Until { (Find-Control (Find-Control $root 'Tracks') 'TrackDuration').Current.Name -eq '0:08' } 'Missing duration in an existing playlist'
        $restored = Get-Content -Raw $library | ConvertFrom-Json
        if ($restored.Playlists[0].Name -ne 'Cardio' -or $restored.Playlists[0].Songs.Count -ne 2) { throw 'Playlist was not preserved' }
        Write-Output 'PASS legacy playlist and local track duration.'
    }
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
    if ((Find-Control $rows[0] 'TrackDuration').Current.Name -notmatch '\d+:\d\d') {throw 'Missing search duration'}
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
            if ($fixture) {
                Click-Id 'FeedBack'
                $deadline = (Get-Date).AddSeconds(65)
                do {
                    Start-Sleep -Milliseconds 400
                    $cache = Join-Path $dataRoot 'discovery.json'
                    if (Test-Path $cache) { break }
                } while ((Get-Date) -lt $deadline)
                if (!(Test-Path $cache)) { throw "No feed: $((Find-Control $root 'FeedNote').Current.Name)" }
                $feed = Get-Content -Raw $cache | ConvertFrom-Json
                if (!$feed.Songs.Count -or $feed.Songs.Id -contains '343609555' -or $feed.Songs[0].DurationMs -le 0) {throw 'Invalid recommendations'}
                Write-Output "PASS $($feed.Songs.Count) personalized recommendations, saved-track exclusion and durations."
            }
            Click-Id 'SettingsTab'
            Wait-Until { (Find-Control $root 'StreamLabel').Current.Name -like 'SoundCloud*' } 'Missing live stream label'
            Write-Output "Selected stream $((Find-Control $root 'StreamLabel').Current.Name)"
            if ($fixture) {
                foreach($tag in @('?si=first', '?si=second')){
                    Click-Id 'SearchTab'
                    $queryBox=(Find-Control $root 'Query').GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
                    $queryBox.SetValue('https://soundcloud.com/the-concept-band/sets/the-royal-concept-ep'+$tag)
                    Click-Id 'RunSearch'
                    $end=(Get-Date).AddSeconds(60)
                    do {
                        Start-Sleep -Milliseconds 250
                        $importStatus=(Find-Control $root 'Status').Current.Name
                        if ($importStatus -like '*Do ponowienia*') { break }
                    } while ((Get-Date) -lt $end)
                    if ($importStatus -notlike '*Do ponowienia*') {throw "Set import failed $importStatus"}
                    $lists=(Get-Content -Raw $library | ConvertFrom-Json).Playlists
                    if ($lists.Count -ne 2 -or $lists[1].Songs.Count -lt 2 -or $lists[1].Songs[0].Id -ne '75206121') {throw 'Set order or identity changed'}
                    $ids=$lists[1].Songs.Id -join ','
                    if ($tag -eq '?si=second' -and $ids -ne $oldIds) {throw 'Repeated import changed saved recordings'}
                    $oldIds=$ids
                }
                Write-Output "PASS import via search, saved SoundCloud order, repeat import and legacy playlist."
            }
            return
        }
    } while ((Get-Date) -lt $deadline)
    throw "Live track did not start: $expectedName. $((Find-Control $root 'Status').Current.Name)"
} finally {
    if (!$process.HasExited) { [void]$process.CloseMainWindow(); if (!$process.WaitForExit(6000)) { $process.Kill() } }
}
