# Measures the idle memory of Central Hub: the Rust process plus every WebView2 process it starts.
# Release check (CLAUDE.md "Release checks") and the T-006 trimming work. Launches the exe,
# waits, samples a few times, prints per-process and total numbers, then closes only the app it started.
# "Private WS" (private working set) is the honest total: it does not double-count memory the
# WebView2 processes share. "Working set" is shown too because Task Manager's details tab uses it.
param(
    [string]$Exe = "$PSScriptRoot\..\src-tauri\target\release\central-hub.exe",
    [int]$WaitSeconds = 10,
    [int]$Samples = 3,
    [switch]$Minimize,
    # Experiment only: extra WebView2 flags passed through WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS,
    # which overrides the flags compiled into the app. Leave empty to measure the app as built.
    [string]$BrowserArgs = ""
)

$ErrorActionPreference = "Stop"
if ($BrowserArgs) { $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $BrowserArgs }
$app = Start-Process $Exe -PassThru
if ($BrowserArgs) { Remove-Item Env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS }
try {
    Start-Sleep $WaitSeconds
    if ($Minimize) {
        Add-Type -Namespace Hub -Name Win -MemberDefinition '[DllImport("user32.dll")] public static extern bool ShowWindow(System.IntPtr h, int c);'
        [Hub.Win]::ShowWindow($app.MainWindowHandle, 6) | Out-Null  # 6 = SW_MINIMIZE
        Start-Sleep $WaitSeconds
    }

    $totals = foreach ($i in 1..$Samples) {
        $all = Get-CimInstance Win32_Process
        $ids = [System.Collections.Generic.List[int]]::new(); $ids.Add($app.Id)
        for ($n = 0; $n -lt $ids.Count; $n++) {
            $all | Where-Object { $_.ParentProcessId -eq $ids[$n] } | ForEach-Object { $ids.Add([int]$_.ProcessId) }
        }
        $perf = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object { $ids -contains [int]$_.IDProcess }
        $rows = $perf | ForEach-Object {
            [pscustomobject]@{
                Name       = $_.Name
                PID        = $_.IDProcess
                PrivateWS  = [math]::Round($_.WorkingSetPrivate / 1MB, 1)
                WorkingSet = [math]::Round($_.WorkingSet / 1MB, 1)
            }
        }
        if ($i -eq $Samples) { $rows | Sort-Object PrivateWS -Descending | Format-Table -AutoSize | Out-String | Write-Host }
        [pscustomobject]@{
            Processes  = $rows.Count
            PrivateWS  = ($rows | Measure-Object PrivateWS -Sum).Sum
            WorkingSet = ($rows | Measure-Object WorkingSet -Sum).Sum
        }
        Start-Sleep 2
    }

    $avg = [pscustomobject]@{
        Processes    = ($totals | Select-Object -Last 1).Processes
        PrivateWS_MB = [math]::Round(($totals | Measure-Object PrivateWS -Average).Average, 1)
        WorkingSetMB = [math]::Round(($totals | Measure-Object WorkingSet -Average).Average, 1)
    }
    $avg | Format-List | Out-String | Write-Host
}
finally {
    Stop-Process -Id $app.Id -ErrorAction SilentlyContinue
}
