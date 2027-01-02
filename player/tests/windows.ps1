# Operates the packaged player through the accessibility tree, the way a screen reader does.
# Everything it writes goes to its own folder. Place is the content of window.json, to choose a monitor. ASCII only, because Windows PowerShell 5.1 reads this file as ANSI.
param([Parameter(Mandatory)][string]$App, [switch]$Offline, [string]$Place)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$work = Join-Path ([IO.Path]::GetTempPath()) ('lunora-test-' + [guid]::NewGuid())
$data = Join-Path $work 'data'
[void](New-Item $data -ItemType Directory)
$library = Join-Path $data 'library.json'

function New-Tone([string]$name, [int]$seconds) {
    $file = Join-Path $work ($name + '.wav')
    $rate = 16000
    $samples = $rate * $seconds
    $writer = New-Object IO.BinaryWriter([IO.File]::Create($file))
    try {
        $writer.Write([Text.Encoding]::ASCII.GetBytes('RIFF')); $writer.Write([int](36 + 2 * $samples))
        $writer.Write([Text.Encoding]::ASCII.GetBytes('WAVEfmt ')); $writer.Write([int]16)
        $writer.Write([int16]1); $writer.Write([int16]1); $writer.Write([int]$rate); $writer.Write([int]($rate * 2)); $writer.Write([int16]2); $writer.Write([int16]16)
        $writer.Write([Text.Encoding]::ASCII.GetBytes('data')); $writer.Write([int](2 * $samples))
        for ($i = 0; $i -lt $samples; $i++) { $writer.Write([int16](4800 * [Math]::Sin($i * 2 * [Math]::PI * 440 / $rate))) }
    } finally { $writer.Dispose() }
    return $file
}
function Find-Id([string]$id) {
    $match = New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::AutomationIdProperty, $id)
    # The tree may change under the search. Every caller looks again.
    try { $script:root.FindFirst([Windows.Automation.TreeScope]::Descendants, $match) } catch { $null }
}
function Get-Name([string]$id) { $e = Find-Id $id; if ($e) { $e.Current.Name } }
function Wait-Until([scriptblock]$condition, [string]$message, [int]$seconds = 15) {
    $end = (Get-Date).AddSeconds($seconds)
    do { try { if (& $condition) { return } } catch {}; Start-Sleep -Milliseconds 120 } while ((Get-Date) -lt $end)
    throw "$message. Track '$(Get-Name 'MiniTitle')', clock '$(Get-Name 'Clock')', status '$(Get-Name 'Status')'"
}
function Get-Pattern([string]$id, $pattern) {
    $script:found = $null
    # A button that has just been enabled gets its action a moment later.
    Wait-Until { $e = Find-Id $id; $e -and $e.Current.IsEnabled -and $e.TryGetCurrentPattern($pattern, [ref]$script:found) } "No $id to use"
    $script:found
}
# A button switched off between the search and the press refuses it. Nothing happened then, so it is safe to press again.
function Invoke-Id([string]$id) { Wait-Until { (Get-Pattern $id ([Windows.Automation.InvokePattern]::Pattern)).Invoke(); $true } "Could not press $id" }
function Switch-Id([string]$id) { (Get-Pattern $id ([Windows.Automation.TogglePattern]::Pattern)).Toggle() }
function Get-Range([string]$id) { (Get-Pattern $id ([Windows.Automation.RangeValuePattern]::Pattern)).Current.Value }
function Set-Range([string]$id, [double]$value) { (Get-Pattern $id ([Windows.Automation.RangeValuePattern]::Pattern)).SetValue($value) }
function Set-Text([string]$id, [string]$value) { (Get-Pattern $id ([Windows.Automation.ValuePattern]::Pattern)).SetValue($value) }
function Read-Library { Get-Content -Raw -Encoding UTF8 $library | ConvertFrom-Json }
function Join-Gains($library) { ($library.Gains | ForEach-Object { [double]$_ }) -join ',' }
function Start-Lunora([string[]]$files) {
    $list = ($files | ForEach-Object { '"' + $_ + '"' }) -join ' '
    $script:process = if ($list) { Start-Process $App -ArgumentList $list -PassThru } else { Start-Process $App -PassThru }
    $end = (Get-Date).AddSeconds(40)
    do {
        Start-Sleep -Milliseconds 100
        $process.Refresh()
        if ($process.HasExited) { throw "The player ended with $($process.ExitCode)" }
        if ((Get-Date) -gt $end) { throw 'No window' }
    } while ($process.MainWindowTitle -ne 'Lunora')
    $script:root = [Windows.Automation.AutomationElement]::FromHandle($process.MainWindowHandle)
}
function Stop-Lunora {
    [void]$process.CloseMainWindow()
    if (!$process.WaitForExit(8000)) { throw 'The player did not close' }
}

$first = New-Tone 'First' 8
$second = New-Tone 'Second' 30
# The way version 2 wrote it.
$previous = @{Playlists = @(@{Name = 'Cardio'; Songs = @(@{Name = 'First'; Artist = 'Test'; FilePath = $first}, @{Name = 'Legacy SoundCloud'; Artist = 'Test'; Id = '343609555'})})}
[IO.File]::WriteAllText($library, ($previous | ConvertTo-Json -Depth 6))
if ($Place) { [IO.File]::WriteAllText((Join-Path $data 'window.json'), $Place) }
$env:LUNORA_DATA = $data
try {
    Start-Lunora $first, $second
    Wait-Until { (Get-Name 'MiniTitle') -eq 'Second' -and (Get-Name 'Clock') -match '^0:0[2-9] / 0:30' } 'The queue did not reach the second track' 40
    $process.Refresh()
    Write-Output "PASS queue; working set $([Math]::Round($process.WorkingSet64 / 1MB)) MB, private $([Math]::Round($process.PrivateMemorySize64 / 1MB)) MB"

    Invoke-Id 'Toggle'
    Wait-Until { (Get-Name 'Toggle') -match '^(Odtw|Play$)' } 'Not paused'
    $stats = Join-Path $data 'listening.json'
    function Get-Heard { ((Get-Content -Raw $stats | ConvertFrom-Json).PSObject.Properties.Value | Measure-Object -Property Ms -Sum).Sum }
    Invoke-Id 'StatsTab'
    Wait-Until { (Test-Path $stats) -and (Get-Heard) -ge 6000 } 'No listening time'
    Start-Sleep 1
    $before = Get-Heard
    if ($before -gt 20000) { throw "Heard $before ms" }
    Set-Range 'Seek' 40
    Wait-Until { (Get-Name 'Clock') -match '^0:1[12] /' } 'Seek failed'
    if ((Get-Heard) -ne $before) { throw 'A seek while paused added listening time' }
    Invoke-Id 'Toggle'
    Wait-Until { (Get-Name 'Clock') -match '^0:1[3-6] /' } 'No sound after a seek'
    Invoke-Id 'Prev'
    Wait-Until { (Get-Name 'MiniTitle') -eq 'First' } 'Previous failed'
    foreach ($i in 1..3) { Invoke-Id 'Next'; Invoke-Id 'Prev' }
    Invoke-Id 'Next'
    Wait-Until { (Get-Name 'MiniTitle') -eq 'Second' -and (Get-Name 'Clock') -match '^0:0[2-9] / 0:30' } 'Fast skipping lost the track'
    $volume = Get-Range 'Volume'
    Invoke-Id 'Mute'
    Wait-Until { (Get-Range 'Volume') -eq 0 } 'Mute failed'
    Invoke-Id 'Mute'
    Wait-Until { (Get-Range 'Volume') -eq $volume } 'Unmute failed'
    Write-Output 'PASS pause, seek, skipping, volume, listening time'

    Invoke-Id 'SettingsTab'
    Switch-Id 'LookMono'
    Set-Range 'LookGlass' 80
    Wait-Until { $look = (Read-Library).Look; $look.Mono -and $look.Glass -eq 80 } 'The look was not saved'
    Invoke-Id 'LookReset'
    Wait-Until { $look = (Read-Library).Look; !$look.Mono -and $look.Glass -eq 50 -and $look.Auto } 'The look was not reset'
    foreach ($setting in @(@('NormalizeVolume', 'Normalize'), @('DataSaver', 'DataSaver'))) {
        $old = (Read-Library).($setting[1])
        Switch-Id $setting[0]
        Wait-Until { (Read-Library).($setting[1]) -ne $old } "$($setting[0]) was not saved"
        Switch-Id $setting[0]
        Wait-Until { (Read-Library).($setting[1]) -eq $old } "$($setting[0]) did not go back"
    }
    if ((Read-Library).DiscordEnabled) { throw 'Discord should start switched off' }
    Invoke-Id 'Cinema'
    Wait-Until { (Get-Name 'CinemaTitle') -eq 'Second' -and !(Find-Id 'PlayerTab') } 'Full screen did not open'
    Invoke-Id 'Cinema'
    Wait-Until { (Find-Id 'PlayerTab') -and !(Find-Id 'CinemaTitle') } 'Full screen did not close'
    Write-Output 'PASS look, black and white, settings, full screen'

    Invoke-Id 'SettingsTab'
    foreach ($step in @(@('LanguageEn', 'en', 'Settings'), @('LanguagePl', 'pl', 'Ustawienia'), @('LanguageEn', 'en', 'Settings'))) {
        Invoke-Id $step[0]
        Wait-Until { (Get-Name 'SettingsTab') -eq $step[2] -and (Read-Library).Language -eq $step[1] } "$($step[0]) did not change the language"
    }
    Write-Output 'PASS English and Polish'

    Invoke-Id 'PlayerTab'
    Invoke-Id 'EqPreset1'
    Wait-Until { $l = Read-Library; $l.Eq -and (Join-Gains $l) -eq '6,4,1,0,-1,0' } 'Bass differs from the phone'
    Invoke-Id 'EqPreset7'
    # Two presses within one frame are more than a hand can do, so wait for each.
    Wait-Until { (Join-Gains (Read-Library)) -eq '3,2,0,-1,0,1' } 'The full sound preset was not saved'
    Invoke-Id 'StudioMode'
    Wait-Until { $l = Read-Library; $l.Studio -and $l.StudioGains.Count -eq 10 -and (Join-Gains $l) -eq '3,2,0,-1,0,1' } 'Studio C lost the classic curve'
    Invoke-Id 'ClassicMode'
    Wait-Until { !(Read-Library).Studio } 'Classic mode did not come back'
    Invoke-Id 'ResetEqButton'
    Wait-Until { (Join-Gains (Read-Library)) -eq '0,0,0,0,0,0' } 'The curve was not cleared'
    Write-Output 'PASS equalizer'

    Invoke-Id 'LibraryTab'
    Invoke-Id 'OpenImport'
    Set-Text 'Link' 'https://soundcloud.com/artist/track'
    Wait-Until { !(Find-Id 'ConfirmImport').Current.IsEnabled } 'A wrong link was accepted'
    Set-Text 'Link' 'https://music.youtube.com/playlist?list=PLMC9KNkIncKtPzgY-5rmhvj7fax8fdxoj'
    Wait-Until { (Find-Id 'ConfirmImport').Current.IsEnabled } 'A good link was refused'
    Invoke-Id 'Cancel'
    Invoke-Id 'PlaylistCard'
    Invoke-Id 'RowPlay'
    Wait-Until { (Get-Name 'MiniTitle') -eq 'First' -and (Get-Name 'Clock') -match '^0:0[1-8] / 0:08' } 'The first row did not play'
    Write-Output 'PASS playlist of version 2, import window'

    if (!$Offline) {
        try {
            foreach ($tag in '?si=first', '?si=second') {
                Invoke-Id 'SearchTab'
                Set-Text 'Query' ('https://soundcloud.com/the-concept-band/sets/the-royal-concept-ep' + $tag)
                Invoke-Id 'RunSearch'
                Wait-Until { (Get-Name 'Status') -match 'Do ponowienia|To retry' } 'The set was not imported' 60
                Start-Sleep 5
                $lists = @((Read-Library).Playlists)
                if ($lists.Count -ne 2 -or $lists[1].Songs.Count -lt 2 -or $lists[1].Songs[0].Id -ne '75206121') { throw 'The set changed its order' }
                $ids = $lists[1].Songs.Id -join ','
                if ($tag -eq '?si=second' -and $ids -ne $old) { throw 'Importing again changed the saved tracks' }
                $old = $ids
            }
            Invoke-Id 'RowPlay'
            Wait-Until { (Get-Name 'Clock') -match '^0:0[2-9] / ' } 'SoundCloud did not play' 40
            $process.Refresh()
            Write-Output "PASS SoundCloud import and playback; working set $([Math]::Round($process.WorkingSet64 / 1MB)) MB"
        } catch { if ($env:GITHUB_ACTIONS) { Write-Output "::warning::SoundCloud: $_" } else { throw } }
    }

    $lists = (Read-Library).Playlists.Count
    Stop-Lunora
    $copies = @(Get-ChildItem (Join-Path $data 'backups') -Filter 'library-*.json')
    if ($copies.Count -ne 1 -or (Get-Content -Raw $copies[0].FullName | ConvertFrom-Json).Playlists[0].Name -ne 'Cardio') { throw 'No copy of the library of version 2' }
    Start-Lunora @()
    Wait-Until { (Get-Name 'SettingsTab') -eq 'Settings' } 'The language was not kept after a restart'
    Invoke-Id 'LibraryTab'
    Wait-Until { Find-Id 'PlaylistCard' } 'The playlist is gone after a restart'
    Stop-Lunora
    $saved = @((Read-Library).Playlists)
    if ($saved.Count -ne $lists -or $saved[0].Name -ne 'Cardio' -or $saved[0].Songs.Count -ne 2) { throw 'The playlist changed' }
    Write-Output 'PASS restart, daily copy, same playlists and language'
} finally {
    if ($process -and !$process.HasExited) { $process.Kill() }
    $env:LUNORA_DATA = $null
}
Remove-Item $work -Recurse -Force -Confirm:$false
