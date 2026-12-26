# Run every check of the repository, one after another (never in parallel):
#
#   cargo test --workspace                                  (rust/)
#   cargo clippy --workspace --all-targets -- -D warnings   (rust/)
#   npm test, npm run lint, npx tsc --noEmit -p .           (web/)
#   python tools/api_doc.py --check                         (docs/api.md is current)
#
#   .\tools\check.ps1              everything
#   .\tools\check.ps1 rust web     only these parts: rust, web, api
#
# Ends with a summary to paste into the pull request, and exits 1 when a check
# failed. Finds cargo, Node.js and Python where build-installer.bat looks, and,
# when RC is unset, the Windows SDK's rc.exe, which the desktop shell's build
# needs. Runs in Windows PowerShell 5.1 and in PowerShell 7.
param(
    [Parameter(Position = 0, ValueFromRemainingArguments = $true)]
    [ValidateSet("rust", "web", "api")]
    [string[]] $Only
)
$ErrorActionPreference = "Stop"
$begin = Get-Date

# With a lower-case drive letter ("d:\...") Vitest loads itself twice and every
# test file fails.
$root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
if ($root -match '^[a-z]:') { $root = $root.Substring(0, 1).ToUpper() + $root.Substring(1) }
$parts = if ($Only) { @($Only) } else { @("rust", "web", "api") }

function Test-Command([string] $Name) { [bool] (Get-Command $Name -ErrorAction SilentlyContinue) }

$windows = $env:OS -eq "Windows_NT"
# Tools that are installed but not on PATH (a window opened before the install).
if ($windows -and -not (Test-Command cargo)) {
    $cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
    if (Test-Path (Join-Path $cargoBin "cargo.exe")) { $env:Path = "$cargoBin;$env:Path" }
}
if ($windows -and -not (Test-Command npm)) {
    $candidates = @(
        $env:NODE_HOME,
        [Environment]::GetEnvironmentVariable("NODE_HOME", "User"),
        [Environment]::GetEnvironmentVariable("NODE_HOME", "Machine"),
        (Join-Path $env:ProgramFiles "nodejs"),
        (Join-Path $env:LOCALAPPDATA "Programs\nodejs")
    )
    foreach ($dir in $candidates) {
        if ($dir -and (Test-Path (Join-Path $dir "npm.cmd"))) { $env:Path = "$dir;$env:Path"; break }
    }
}
if ($windows -and ($parts -contains "rust") -and -not $env:RC -and -not (Test-Command rc.exe)) {
    # tauri-winres (the desktop shell's icon and version resource) needs rc.exe.
    $sdk = Join-Path ${env:ProgramFiles(x86)} "Windows Kits\10\bin"
    $arches = @(if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "arm64" }) + "x64"
    $dirs = @(Get-ChildItem $sdk -Directory -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -match '^\d+(\.\d+){3}$' } |
        Sort-Object { [version] $_.Name } -Descending |
        ForEach-Object { $_.FullName }) + $sdk
    $rc = foreach ($dir in $dirs) {
        foreach ($arch in $arches) {
            $path = Join-Path $dir "$arch\rc.exe"
            if (Test-Path $path) { $path }
        }
    }
    if ($rc) {
        $env:RC = @($rc)[0]
        Write-Host "RC=$env:RC"
    } else {
        Write-Warning "rc.exe was not found (Windows SDK): the desktop shell may not build"
    }
}

# A Python 3 that runs: the Microsoft Store's "python" only offers to install one.
function Find-Python {
    $ErrorActionPreference = "Continue"
    foreach ($name in "py", "python3", "python") {
        foreach ($cmd in @(Get-Command $name -All -CommandType Application -ErrorAction SilentlyContinue)) {
            $prefix = @(if ($name -eq "py") { "-3" })
            try {
                $major = & $cmd.Source @prefix -c "import sys; print(sys.version_info[0])" 2>$null
                if ($LASTEXITCODE -eq 0 -and "$major".Trim() -eq "3") { return @($cmd.Source) + $prefix }
            } catch {
                continue
            }
        }
    }
    return $null
}

$results = New-Object System.Collections.Generic.List[object]

# Run one check in $Dir, showing its output; $Describe turns the output (colour
# codes removed) into the summary's words.
function Invoke-Check {
    param([string] $Label, [string] $Dir, [string[]] $Command, [scriptblock] $Describe)
    # Native programs write progress to stderr: never an error by itself here.
    $ErrorActionPreference = "Continue"
    Write-Host ""
    Write-Host "==> $Label" -ForegroundColor Cyan
    $started = Get-Date
    $exe = $Command[0]
    $arguments = @($Command | Select-Object -Skip 1)
    if (-not (Test-Command $exe)) {
        Write-Host "$exe was not found" -ForegroundColor Red
        $results.Add([pscustomobject] @{ Label = $Label; Ok = $false; Detail = "$exe not found"; Seconds = 0 })
        return
    }
    Push-Location $Dir
    try {
        $lines = @(& $exe @arguments 2>&1 | ForEach-Object {
                $line = "$_"
                Write-Host $line
                $line
            })
        $code = $LASTEXITCODE
    } catch {
        Write-Host "$_" -ForegroundColor Red
        $lines = @("$_")
        $code = 1
    } finally {
        Pop-Location
    }
    $text = ($lines -join "`n") -replace "\x1b\[[0-9;?]*[A-Za-z]", ""
    $ok = $code -eq 0
    $results.Add([pscustomobject] @{
            Label = $Label
            Ok = $ok
            Detail = [string] (& $Describe $text $ok)
            Seconds = [int] ((Get-Date) - $started).TotalSeconds
        })
}

# "1 error", "N errors": the matches of $Pattern in $Text.
function Get-Errors([string] $Text, [string] $Pattern) {
    $n = [regex]::Matches($Text, $Pattern).Count
    if ($n -eq 1) { "1 error" } else { "$n errors" }
}

$rustDir = Join-Path $root "rust"
$webDir = Join-Path $root "web"
# npm.cmd over npm.ps1 on Windows: a plain program, whatever the execution policy.
$npm = if (Test-Command npm.cmd) { "npm.cmd" } else { "npm" }
$npx = if (Test-Command npx.cmd) { "npx.cmd" } else { "npx" }

if ($parts -contains "rust") {
    Invoke-Check "cargo test --workspace" $rustDir @("cargo", "test", "--workspace") {
        param($text, $ok)
        $passed = 0
        $failed = 0
        foreach ($m in [regex]::Matches($text, 'test result: \w+\. (\d+) passed; (\d+) failed')) {
            $passed += [int] $m.Groups[1].Value
            $failed += [int] $m.Groups[2].Value
        }
        if ($passed + $failed -eq 0) { "no tests ran" }
        elseif ($failed) { "$failed failed, $passed passed" }
        else { "$passed passed" }
    }
    Invoke-Check "cargo clippy --workspace --all-targets -- -D warnings" $rustDir @("cargo", "clippy", "--workspace", "--all-targets", "--", "-D", "warnings") {
        param($text, $ok)
        if ($ok) { "clean" } else { Get-Errors $text '(?m)^error(\[\w+\])?: (?!could not compile|aborting due to)' }
    }
}

if ($parts -contains "web") {
    Invoke-Check "npm test" $webDir @($npm, "test") {
        param($text, $ok)
        $tests = [regex]::Match($text, '(?m)^\s*Tests\s+(.+?)\s+\(\d+\)\s*$')
        $files = [regex]::Match($text, '(?m)^\s*Test Files\s+.+?\((\d+)\)\s*$')
        if (-not $tests.Success) { "no summary" }
        elseif ($files.Success) { "$($tests.Groups[1].Value), $($files.Groups[1].Value) files" }
        else { $tests.Groups[1].Value }
    }
    Invoke-Check "npm run lint" $webDir @($npm, "run", "lint") {
        param($text, $ok)
        $problems = [regex]::Match($text, '(\d+ problems?) \(')
        if ($ok) { "clean" } elseif ($problems.Success) { $problems.Groups[1].Value } else { "see the output" }
    }
    Invoke-Check "npx tsc --noEmit -p ." $webDir @($npx, "tsc", "--noEmit", "-p", ".") {
        param($text, $ok)
        if ($ok) { "clean" } else { Get-Errors $text 'error TS\d+' }
    }
}

if ($parts -contains "api") {
    $python = Find-Python
    $label = "python tools/api_doc.py --check"
    if ($python) {
        Invoke-Check $label $root (@($python) + @("tools/api_doc.py", "--check")) {
            param($text, $ok)
            # Its last line says whether docs/api.md is current, or what went wrong.
            @($text -split "`n" | Where-Object { $_.Trim() })[-1]
        }
    } else {
        Write-Host ""
        Write-Host "==> $label" -ForegroundColor Cyan
        Write-Host "Python 3 was not found" -ForegroundColor Red
        $results.Add([pscustomobject] @{ Label = $label; Ok = $false; Detail = "Python 3 not found"; Seconds = 0 })
    }
}

$failed = @($results | Where-Object { -not $_.Ok })
$elapsed = (Get-Date) - $begin
Write-Host ""
Write-Host ("=" * 72)
foreach ($r in $results) {
    $mark = if ($r.Ok) { "ok    " } else { "FAILED" }
    $colour = if ($r.Ok) { "Green" } else { "Red" }
    Write-Host ("{0}  {1,4}s  {2}: {3}" -f $mark, $r.Seconds, $r.Label, $r.Detail) -ForegroundColor $colour
}
$time = "{0}m {1:00}s" -f [int] [math]::Floor($elapsed.TotalMinutes), $elapsed.Seconds
if ($failed.Count) {
    Write-Host "$($failed.Count) of $($results.Count) checks failed ($time)" -ForegroundColor Red
} else {
    Write-Host "All checks passed ($time)" -ForegroundColor Green
}

# For the pull request.
Write-Host ""
Write-Host "## How it was checked"
Write-Host ""
foreach ($r in $results) {
    $result = if ($r.Ok) { $r.Detail } else { "**failed** ($($r.Detail))" }
    Write-Host ("- ``{0}``: {1}" -f $r.Label, $result)
}
$skipped = @("rust", "web", "api" | Where-Object { $parts -notcontains $_ })
if ($skipped.Count) { Write-Host "- Not run: $($skipped -join ', ')" }

exit $(if ($failed.Count) { 1 } else { 0 })
