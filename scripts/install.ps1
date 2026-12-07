$ErrorActionPreference = 'Stop'
if ($args.Count -eq 1 -and $args[0] -in @('--help', '-h')) {
    Write-Output 'Usage: ./scripts/install.ps1 [--no-hooks]'
    Write-Output 'Install the pinned Rust toolchain, sccache, dprint, and the Crosswinds pre-commit hook.'
    Write-Output 'Use --no-hooks to install tools only, for example in CI.'
    return
}
if ($args.Count -gt 0 -and ($args.Count -ne 1 -or $args[0] -ne '--no-hooks')) {
    throw 'Unknown argument. See ./scripts/install.ps1 --help.'
}
$InstallHook = $args.Count -eq 0

function Invoke-Native {
    param([string]$Executable, [string[]]$Arguments)
    & $Executable @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Executable exited with status $LASTEXITCODE." }
}

function Test-ToolVersion {
    param([string]$Tool, [string]$Version)
    $Command = Get-Command $Tool -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    return ($null -ne $Command -and (& $Command.Source --version) -eq "$Tool $Version")
}

function Assert-Checksum {
    param([string]$Path, [string]$Expected)
    if (!$Expected -or (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash -ne $Expected) {
        throw "Checksum mismatch for $Path."
    }
}

$Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$Versions = Get-Content (Join-Path $PSScriptRoot 'tool-versions.env') -Raw | ConvertFrom-StringData
$CargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
$Bin = Join-Path $CargoHome 'bin'
$null = New-Item -ItemType Directory -Path $Bin -Force
$env:Path = "$Bin;$env:Path"
$Arch = switch ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()) {
    X64 { 'x86_64' }
    Arm64 { 'aarch64' }
    default { throw 'Crosswinds supports x86-64 and ARM64 tool installs.' }
}
$Target = "$Arch-pc-windows-msvc"
$Scratch = (New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ("crosswinds-tools-" + [Guid]::NewGuid()))).FullName
Push-Location $Root
try {
    if (!(Get-Command rustup -CommandType Application -ErrorAction SilentlyContinue)) {
        $Installer = Join-Path $Scratch 'rustup-init.exe'
        Invoke-WebRequest "https://static.rust-lang.org/rustup/dist/$Target/rustup-init.exe" -OutFile $Installer
        Invoke-Native $Installer @('-y', '--profile', 'minimal', '--default-toolchain', 'none', '--no-modify-path')
    }
    Invoke-Native 'rustup' @('install', '--no-update', '--no-self-update')
    Invoke-Native 'rustfmt' @('--version')
    Invoke-Native 'cargo' @('clippy', '--version')
    if (!(Test-ToolVersion 'sccache' $Versions.SCCACHE_VERSION)) {
        $Bundle = "sccache-v$($Versions.SCCACHE_VERSION)-$Target"
        $Release = "https://github.com/mozilla/sccache/releases/download/v$($Versions.SCCACHE_VERSION)"
        $Archive = Join-Path $Scratch 'sccache.zip'
        Invoke-WebRequest "$Release/$Bundle.zip" -OutFile $Archive
        $ChecksumFile = Join-Path $Scratch 'sccache.sha256'
        Invoke-WebRequest "$Release/$Bundle.zip.sha256" -OutFile $ChecksumFile
        $Checksum = (Get-Content -LiteralPath $ChecksumFile -Raw) -split '\s+'
        Assert-Checksum $Archive $Checksum[0]
        Expand-Archive -LiteralPath $Archive -DestinationPath $Scratch
        Copy-Item -LiteralPath (Join-Path $Scratch "$Bundle/sccache.exe") -Destination $Bin -Force
    }
    if (!(Test-ToolVersion 'dprint' $Versions.DPRINT_VERSION)) {
        $Bundle = "dprint-$Target.zip"
        $Release = "https://github.com/dprint/dprint/releases/download/$($Versions.DPRINT_VERSION)"
        $Archive = Join-Path $Scratch 'dprint.zip'
        Invoke-WebRequest "$Release/$Bundle" -OutFile $Archive
        $ChecksumFile = Join-Path $Scratch 'dprint.sha256'
        Invoke-WebRequest "$Release/SHASUMS256.txt" -OutFile $ChecksumFile
        $Checksums = Get-Content -LiteralPath $ChecksumFile
        $Checksum = $Checksums | Where-Object { $_ -match "\s+\*?$([regex]::Escape($Bundle))$" } | Select-Object -First 1
        Assert-Checksum $Archive (($Checksum -split '\s+')[0])
        Expand-Archive -LiteralPath $Archive -DestinationPath (Join-Path $Scratch 'dprint')
        Copy-Item -LiteralPath (Join-Path $Scratch 'dprint/dprint.exe') -Destination $Bin -Force
    }
    if ($env:GITHUB_PATH) {
        Add-Content -LiteralPath $env:GITHUB_PATH -Value $Bin -Encoding UTF8
    } else {
        $UserPath = [Environment]::GetEnvironmentVariable('Path', 'User')
        if ($Bin -notin ($UserPath -split ';')) {
            [Environment]::SetEnvironmentVariable('Path', ("$Bin;$UserPath").TrimEnd(';'), 'User')
        }
    }

    if ($InstallHook) {
        Invoke-Native 'git' @('submodule', 'update', '--init', '--', 'deps/dprint-pre-commit')
        $ExistingHooks = & git config --get core.hooksPath
        if ($LASTEXITCODE -gt 1) { throw 'Could not read core.hooksPath.' }
        if ($ExistingHooks -and $ExistingHooks -ne 'git-hooks') {
            throw "Existing core.hooksPath $ExistingHooks. Call git-hooks/pre-commit from its pre-commit hook."
        }
        if (!$ExistingHooks) {
            $HookDir = Invoke-Native 'git' @('rev-parse', '--path-format=absolute', '--git-path', 'hooks')
            $null = New-Item -ItemType Directory -Path $HookDir -Force
            $Hook = Join-Path $HookDir 'pre-commit'
            $Source = Join-Path $Root 'git-hooks/pre-commit'
            $ExistingHook = Get-Item -LiteralPath $Hook -Force -ErrorAction SilentlyContinue
            if ($ExistingHook -and (!$ExistingHook.LinkType -or $ExistingHook.Target -ne $Source)) {
                throw "Existing hook at $Hook. Call git-hooks/pre-commit from it."
            }
            if (!$ExistingHook) {
                try {
                    $null = New-Item -ItemType SymbolicLink -Path $Hook -Target $Source
                } catch [System.UnauthorizedAccessException] {
                    Invoke-Native 'git' @('config', '--local', 'core.hooksPath', 'git-hooks')
                    Write-Output 'Windows denied symlink creation. Git will use the checked-in hook via core.hooksPath.'
                }
            }
        }
    }
    Invoke-Native 'sccache' @('--version')
    Invoke-Native 'dprint' @('--version')
} finally {
    Pop-Location
    Remove-Item -LiteralPath $Scratch -Recurse -Force
}
