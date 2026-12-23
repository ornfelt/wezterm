# Launches the locally built (custom) wezterm from this checkout without touching
# the wezterm that is installed under C:\Program Files\WezTerm. Both read the same
# config file, so the only difference is the binary.
#
# Usage examples:
#
# run the custom build (uses the same ~/.wezterm.lua as the installed wezterm):
# .\run-custom-wezterm.ps1
#
# build release first, then run:
# .\run-custom-wezterm.ps1 -Build
#
# rebuild only, leaving the window you are in alone:
# .\run-custom-wezterm.ps1 -Build -NoRun
#
# run a checkout in another directory (positional or named):
# .\run-custom-wezterm.ps1 C:\src\wezterm
# .\run-custom-wezterm.ps1 -Path C:\src\wezterm
#
# open the new window in a specific directory:
# .\run-custom-wezterm.ps1 -Cwd C:\Users\jonas\dev
#
# try a throwaway config instead of the real one:
# .\run-custom-wezterm.ps1 -Config C:\temp\smear-test.lua
#
# print the equivalent commands instead of running anything:
# .\run-custom-wezterm.ps1 -Build -ShowCmd
#
# print this help and exit (help / -h / --help, any casing):
# .\run-custom-wezterm.ps1 help
# .\run-custom-wezterm.ps1 -Help

param(
    [Parameter(Position = 0)]
    [Alias('Path')]
    [string]$RepoPath = $PSScriptRoot,

    # Run `cargo build --release` before launching
    [switch]$Build,

    # Build only; don't launch a window afterwards
    [switch]$NoRun,

    # Config file to pass through to wezterm; default is wezterm's own lookup,
    # which finds the same ~/.wezterm.lua the installed wezterm uses
    [string]$Config,

    # Directory the new window should start in
    [string]$Cwd,

    # Print the commands this run would execute instead of executing them
    [switch]$ShowCmd,

    # Print usage information and exit
    [Alias('h')]
    [switch]$Help
)

function Write-Ok      ([string]$m) { Write-Host $m -ForegroundColor Green }
function Write-Err     ([string]$m) { Write-Host $m -ForegroundColor Red }
function Write-Warn    ([string]$m) { Write-Host $m -ForegroundColor DarkYellow }
function Write-Info    ([string]$m) { Write-Host $m -ForegroundColor Cyan }
function Write-InfoAlt ([string]$m) { Write-Host $m -ForegroundColor Magenta }

# `help`, `--help` and friends are not parameter names, so PowerShell binds them
# as the positional $RepoPath; -Help / -h bind the switch above. `-contains` is
# case-insensitive, which covers HELP, --Help and so on.
$HelpTokens = @('help', '-help', '--help', '/help', 'h', '-h', '--h', '/h', '/?', '-?')

function Show-Help {
    Write-InfoAlt 'run-custom-wezterm.ps1 - run the locally built (custom) wezterm'
    Write-Host ''
    Write-Host 'Launches the wezterm built in this checkout without touching the wezterm'
    Write-Host 'installed under C:\Program Files\WezTerm. Both read the same config file,'
    Write-Host 'so the only difference is the binary.'
    Write-Host ''
    Write-Info 'Usage:'
    Write-Host '  .\run-custom-wezterm.ps1 [[-Path] <dir>] [-Build] [-NoRun] [-Config <file>] [-Cwd <dir>] [-ShowCmd]'
    Write-Host ''
    Write-Info 'Options:'
    Write-Host '  -Path <dir>       wezterm checkout to build/run; also accepted positionally'
    Write-Host "                    (default: $PSScriptRoot)"
    Write-Host '  -Build            run cargo build --release before launching'
    Write-Host '  -NoRun            build only; do not launch a window afterwards'
    Write-Host '  -Config <file>    config file to pass to wezterm'
    Write-Host '                    (default: wezterm''s own lookup, ~\.wezterm.lua)'
    Write-Host '  -Cwd <dir>        directory the new window should start in'
    Write-Host '  -ShowCmd          print the equivalent commands instead of running them'
    Write-Host '  -Help, -h, help   show this help'
    Write-Host ''
    Write-Info 'Examples:'
    Write-Host '  .\run-custom-wezterm.ps1                        run the custom build'
    Write-Host '  .\run-custom-wezterm.ps1 -Build                 build release, then run'
    Write-Host '  .\run-custom-wezterm.ps1 -Build -NoRun          rebuild only'
    Write-Host '  .\run-custom-wezterm.ps1 C:\src\wezterm         use another checkout'
    Write-Host '  .\run-custom-wezterm.ps1 -Cwd C:\Users\jonas\dev'
    Write-Host '  .\run-custom-wezterm.ps1 -Config C:\temp\smear-test.lua'
    Write-Host '  .\run-custom-wezterm.ps1 -Build -ShowCmd        print, do not execute'
    Write-Host ''
    Write-Warn 'Notes:'
    Write-Warn '  Without -Build the binary is looked up in CARGO_TARGET_DIR, target\, build\,'
    Write-Warn '  any other target*\ or build*\ directory, then the target dir cargo reports;'
    Write-Warn '  a release build is preferred, and a debug one is used only when there is no'
    Write-Warn '  release build.'
    Write-Warn '  Windows locks a running exe, so -Build renames an in-use wezterm-gui.exe'
    Write-Warn '  aside to let the link succeed; open windows keep the old build until they'
    Write-Warn '  are restarted.'
    Write-Warn '  Building needs Strawberry Perl for the vendored openssl:'
    Write-Warn '    winget install StrawberryPerl.StrawberryPerl'
    Write-Warn '  On machines whose name contains "devpc", -Build also sets'
    Write-Warn '    $env:CARGO_HTTP_CHECK_REVOKE = "false"'
}

if ($Help -or ($HelpTokens -contains $RepoPath)) {
    Show-Help
    return
}

# Strawberry Perl is required to build the vendored openssl on Windows, and it
# must come ahead of the perl that ships with Git
$StrawberryBinDirs = @(
    'C:\Strawberry\c\bin',
    'C:\Strawberry\perl\site\bin',
    'C:\Strawberry\perl\bin'
)

# On devpc machines cargo's certificate revocation check fails, so builds there
# need CARGO_HTTP_CHECK_REVOKE=false. `-like` is case-insensitive.
$IsDevPc = [bool]($env:COMPUTERNAME -like '*devpc*')

# Windows PowerShell leaves $PSScriptRoot empty in the param default when the
# script is started with powershell -File
if (-not $RepoPath) { $RepoPath = $PSScriptRoot }
$RepoPath = [System.IO.Path]::GetFullPath($RepoPath)

# cargo builds into <target dir>\release (or \debug). The target dir is
# `target` unless CARGO_TARGET_DIR or a .cargo/config build.target-dir moves
# it; `cargo metadata` knows the answer, at the cost of running cargo.
function Get-CargoTargetDir {
    if (Get-Command cargo -ErrorAction SilentlyContinue) {
        $json = cargo metadata --format-version 1 --no-deps --manifest-path (Join-Path $RepoPath 'Cargo.toml') 2>$null | Out-String
        if ($LASTEXITCODE -eq 0 -and $json -match '"target_directory":"((?:[^"\\]|\\.)*)"') {
            return [regex]::Unescape($Matches[1])
        }
    }
    if ($env:CARGO_TARGET_DIR) { return [System.IO.Path]::GetFullPath($env:CARGO_TARGET_DIR) }
    return (Join-Path $RepoPath 'target')
}

# Directories that may hold a build, in the order they are searched:
# CARGO_TARGET_DIR, target, build, then any other target* / build* directory
function Get-TargetDirs {
    $dirs = @()
    if ($env:CARGO_TARGET_DIR) { $dirs += [System.IO.Path]::GetFullPath($env:CARGO_TARGET_DIR) }
    $dirs += (Join-Path $RepoPath 'target'), (Join-Path $RepoPath 'build')
    $dirs += @(Get-ChildItem -Path $RepoPath -Directory -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -like 'target*' -or $_.Name -like 'build*' } |
        Sort-Object Name | ForEach-Object { $_.FullName })
    $seen = @{}
    return @($dirs | Where-Object { $k = $_.TrimEnd('\').ToLowerInvariant(); if ($seen[$k]) { $false } else { $seen[$k] = $true; $true } })
}

# The binary to launch: a release build from the first directory that has one,
# else a debug build, else (cargo's own target dir may live elsewhere) the same
# search in the directory cargo metadata reports; $null when there is none
function Find-ExePath {
    $dirs = @(Get-TargetDirs)
    foreach ($round in 1, 2) {
        foreach ($cargoProfile in @('release', 'debug')) {
            foreach ($d in $dirs) {
                $c = Join-Path $d "$cargoProfile\wezterm-gui.exe"
                if (Test-Path $c) { return @{ Path = $c; Debug = ($cargoProfile -eq 'debug') } }
            }
        }
        $dirs = @(Get-CargoTargetDir)
    }
    return $null
}

$DefaultExePath = Join-Path $RepoPath 'target\release\wezterm-gui.exe'
$ExePath = $DefaultExePath
$LaunchIsDebug = $false
if ($Build) {
    # Where this build's binary lands, which is also the one to move aside
    $ExePath = Join-Path (Get-CargoTargetDir) 'release\wezterm-gui.exe'
} else {
    $found = Find-ExePath
    if ($found) {
        $ExePath = $found.Path
        $LaunchIsDebug = $found.Debug
    }
}
# Windows refuses to overwrite a running exe, so a rebuild while a custom
# wezterm window is open fails at the link step. Renaming it aside is allowed
# even while it runs, and the leftover is cleaned up by a later build. The name
# has this run's time: a window left open since an earlier rebuild still holds
# the exe that rebuild renamed.
$ExeDir = Split-Path $ExePath -Parent
$LockedExePath = Join-Path $ExeDir "wezterm-gui.$(Get-Date -Format 'yyyyMMdd-HHmmss').locked-old.exe"
$LockedExeFilter = 'wezterm-gui*.locked-old.exe'

# A failed build leaves no new binary: put the one renamed aside back
function Restore-LockedExe {
    if ((Test-Path $LockedExePath) -and -not (Test-Path $ExePath)) { Rename-Item $LockedExePath (Split-Path $ExePath -Leaf) }
}

$weztermArgs = @('start')
if ($Cwd) { $weztermArgs += @('--cwd', $Cwd) }

# wezterm wants --config-file before the subcommand
$leadingArgs = @()
if ($Config) { $leadingArgs += @('--config-file', $Config) }
$weztermArgs = $leadingArgs + $weztermArgs

if ($ShowCmd) {
    $origin = '# equivalent of: .\run-custom-wezterm.ps1'
    if ($Build) { $origin += ' -Build' }
    if ($NoRun) { $origin += ' -NoRun' }
    if ($Config) { $origin += " -Config $Config" }
    if ($Cwd) { $origin += " -Cwd $Cwd" }
    Write-InfoAlt $origin
    if ($Build) {
        Write-Host ('Get-ChildItem "{0}" -Filter "{1}" | Remove-Item -Force -ErrorAction SilentlyContinue' -f $ExeDir, $LockedExeFilter)
        Write-Host ('if (Get-Process wezterm-gui -ErrorAction SilentlyContinue | Where-Object {{ $_.Path -eq "{0}" }}) {{ Rename-Item "{0}" "{1}" }}' -f $ExePath, (Split-Path $LockedExePath -Leaf))
        Write-Host ('$env:PATH = "{0};" + $env:PATH' -f ($StrawberryBinDirs -join ';'))
        if ($IsDevPc) {
            Write-InfoAlt "# devpc detected ($env:COMPUTERNAME)"
            Write-Host '$env:CARGO_HTTP_CHECK_REVOKE = "false"'
        }
        Write-Host ('cargo build --release --manifest-path "{0}\Cargo.toml" -p wezterm-gui -p wezterm' -f $RepoPath)
    }
    if (-not $NoRun) {
        $quoted = $weztermArgs | ForEach-Object { '"{0}"' -f $_ }
        Write-Host ('& "{0}" {1}' -f $ExePath, ($quoted -join ' '))
    }
    return
}

if ($Build) {
    Write-Info "Building release binaries in $RepoPath ..."
    foreach ($dir in $StrawberryBinDirs) {
        if (-not (Test-Path $dir)) {
            Write-Warn "Strawberry Perl dir not found: $dir"
            Write-Warn 'Install it with: winget install StrawberryPerl.StrawberryPerl'
        }
    }
    # Drop earlier builds' leftovers, unless a window is still using them
    Get-ChildItem -LiteralPath $ExeDir -Filter $LockedExeFilter -ErrorAction SilentlyContinue |
        ForEach-Object { try { Remove-Item -LiteralPath $_.FullName -Force -ErrorAction Stop } catch {} }
    # Get a running custom wezterm out of the linker's way
    $running = @(Get-Process wezterm-gui -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -eq $ExePath })
    if ($running.Count -gt 0) {
        Write-Warn "$($running.Count) window(s) are running this binary; renaming it aside so the build can link."
        Write-Warn 'Those windows keep running the old build until you restart them.'
        try { Rename-Item $ExePath (Split-Path $LockedExePath -Leaf) -ErrorAction Stop } catch {
            Write-Err "Could not move the running binary aside: $($_.Exception.Message)"
            exit 1
        }
    }

    $env:PATH = ($StrawberryBinDirs -join ';') + ';' + $env:PATH
    if ($IsDevPc) {
        Write-InfoAlt "devpc detected (COMPUTERNAME: $env:COMPUTERNAME); setting CARGO_HTTP_CHECK_REVOKE=false for this build."
        $env:CARGO_HTTP_CHECK_REVOKE = "false"
    }
    cargo build --release --manifest-path (Join-Path $RepoPath 'Cargo.toml') -p wezterm-gui -p wezterm
    if ($LASTEXITCODE -ne 0) {
        Restore-LockedExe
        Write-Err "cargo build failed with exit code $LASTEXITCODE"
        exit $LASTEXITCODE
    }
    Write-Ok 'Build finished.'
    if ($NoRun) {
        Write-Info 'Not launching (-NoRun). Restart any open custom window to pick this build up.'
        return
    }
}

if (-not (Test-Path $ExePath)) {
    if ($Build) {
        Write-Err "The build finished but its binary is missing: $ExePath"
    } else {
        Write-Err 'Not built yet: no wezterm-gui.exe in any release or debug build directory.'
        Write-Warn ('Searched: ' + ((@(Get-TargetDirs) + @(Get-CargoTargetDir) | Select-Object -Unique) -join ', '))
    }
    Write-Warn 'Run this script with -Build, or run cargo build --release yourself.'
    exit 1
}
if ($LaunchIsDebug) {
    Write-Warn "No release build found; running a debug build, which is much slower: $ExePath"
} elseif ($ExePath -ne $DefaultExePath) {
    Write-InfoAlt "No target\release build; using the one found in $(Split-Path (Split-Path $ExePath -Parent) -Parent)."
}

$installed = 'C:\Program Files\WezTerm\wezterm-gui.exe'
if (Test-Path $installed) {
    Write-Info "Installed wezterm is left alone: $installed"
}
Write-Info "Launching custom build: $ExePath"
if ($Config) {
    Write-InfoAlt "Config file: $Config"
} else {
    Write-InfoAlt 'Config file: wezterm default lookup (same file as the installed wezterm)'
}

& $ExePath @weztermArgs
if ($LASTEXITCODE -ne 0) {
    Write-Err "wezterm-gui exited with code $LASTEXITCODE"
    exit $LASTEXITCODE
}
Write-Ok 'Done.'
