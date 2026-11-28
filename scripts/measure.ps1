<#
.SYNOPSIS
    Measures the resource use of the running program, idle then active.

.DESCRIPTION
    Samples the process once per second from the outside, without touching
    it, in two phases:
      1. idle:   nothing must be touched;
      2. active: the person keeps changing the volume (wheel and keys).
    For each phase it reports the processor time consumed, memory, threads
    and handles. Processor time comes from the kernel's own accounting for
    the process (user + kernel time), so short bursts between two samples
    are not missed.

    The program must already be running. Results are printed and, when -Out
    is given, also appended to that file.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\measure.ps1 -Out local\raw\measure.txt
#>
param(
    [string]$Name = "omnivolume",
    [int]$IdleSeconds = 60,
    [int]$ActiveSeconds = 30,
    [string]$Out = ""
)

function Write-Result([string]$line) {
    Write-Host $line
    if ($Out) { Add-Content -Path $Out -Value $line -Encoding utf8 }
}

function Measure-Phase([System.Diagnostics.Process]$process, [string]$label, [int]$seconds) {
    $cores = [Environment]::ProcessorCount
    $process.Refresh()
    $cpuStart = $process.TotalProcessorTime.TotalMilliseconds
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $workingSet = New-Object System.Collections.Generic.List[double]
    $private = New-Object System.Collections.Generic.List[double]

    for ($i = $seconds; $i -gt 0; $i--) {
        Write-Host -NoNewline ("`r  {0,3} s left " -f $i)
        Start-Sleep -Seconds 1
        $process.Refresh()
        if ($process.HasExited) { throw "process exited during the measurement" }
        $workingSet.Add($process.WorkingSet64 / 1MB)
        $private.Add($process.PrivateMemorySize64 / 1MB)
    }
    Write-Host "`r                 "

    $elapsedMs = $clock.Elapsed.TotalMilliseconds
    $cpuMs = $process.TotalProcessorTime.TotalMilliseconds - $cpuStart
    $ws = $workingSet | Measure-Object -Minimum -Maximum -Average
    $pv = $private | Measure-Object -Minimum -Maximum -Average

    Write-Result ("phase                : {0}" -f $label)
    Write-Result ("duration             : {0:N1} s" -f ($elapsedMs / 1000))
    Write-Result ("processor time used  : {0:N1} ms" -f $cpuMs)
    Write-Result ("share of one core    : {0:N4} %" -f (100 * $cpuMs / $elapsedMs))
    Write-Result ("share of the machine : {0:N5} % ({1} logical processors)" -f (100 * $cpuMs / $elapsedMs / $cores), $cores)
    Write-Result ("working set (MB)     : min {0:N2}  avg {1:N2}  max {2:N2}" -f $ws.Minimum, $ws.Average, $ws.Maximum)
    Write-Result ("private bytes (MB)   : min {0:N2}  avg {1:N2}  max {2:N2}" -f $pv.Minimum, $pv.Average, $pv.Maximum)
    Write-Result ("threads              : {0}" -f $process.Threads.Count)
    Write-Result ("handles              : {0}" -f $process.HandleCount)
    Write-Result ""
}

$process = Get-Process -Name $Name -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $process) {
    Write-Error "process '$Name' is not running: start it first"
    exit 1
}

Write-Result ("measurement of {0} (pid {1}), started {2:yyyy-MM-dd HH:mm:ss}, process running since {3:HH:mm:ss}" -f $Name, $process.Id, (Get-Date), $process.StartTime)
Write-Result ""

Write-Host ""
Write-Host "PHASE 1 of 2 - IDLE: do not touch the volume for $IdleSeconds seconds." -ForegroundColor Yellow
Measure-Phase $process "idle" $IdleSeconds

[Console]::Beep(880, 300)
Write-Host "PHASE 2 of 2 - ACTIVE: keep turning the wheel and pressing the volume keys for $ActiveSeconds seconds." -ForegroundColor Yellow
Measure-Phase $process "active" $ActiveSeconds

[Console]::Beep(660, 300)
Write-Host "Done." -ForegroundColor Green
