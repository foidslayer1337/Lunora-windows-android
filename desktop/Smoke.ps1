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
$second = Write-Tone 'Second' 12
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
        if ($title.Current.Name -eq 'Second' -and $clock.Current.Name -match '^0:0[2-9] / 0:12') {
            $localRam = [Math]::Round($process.WorkingSet64/1MB,1)
            $advanced = $true
            break
        }
    } while ((Get-Date) -lt $deadline)
    if (!$advanced) { throw "No advancing second track. Title=$($title.Current.Name) clock=$($clock.Current.Name) status=$((Find-Control $root 'Status').Current.Name)" }
    Write-Output "PASS local queue advanced and decoded second track; working set $localRam MiB."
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
    $rows[0].GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Select()
    $rows[0].SetFocus()
    Add-Type -AssemblyName System.Windows.Forms
    [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
    $deadline = (Get-Date).AddSeconds(55)
    do {
        Start-Sleep -Milliseconds 500
        $name = (Find-Control $root 'MiniTitle').Current.Name
        $stamp = (Find-Control $root 'Clock').Current.Name
        if ($name -ne 'Second' -and $stamp -match '^0:0[2-9] / ') {
            $process.Refresh()
            Write-Output "PASS SoundCloud playback; steady application working set $([Math]::Round($process.WorkingSet64/1MB,1)) MiB."
            return
        }
    } while ((Get-Date) -lt $deadline)
    Write-Warning "Live playback not confirmed: $((Find-Control $root 'Status').Current.Name)"
} finally {
    if (!$process.HasExited) { [void]$process.CloseMainWindow(); if (!$process.WaitForExit(6000)) { $process.Kill() } }
}