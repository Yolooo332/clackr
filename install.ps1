# Install clackr on Windows so that typing `clackr` just works.
#
#   .\install.ps1      from a checkout: builds it (needs Rust)
#   otherwise:         downloads the latest release
#
# Writes one file, and adds its folder to your own PATH if it is not there.
# $env:CLACKR_BIN picks the folder; PATH is then left alone.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

function Install-Clackr {
    $repo = 'https://github.com/Yolooo332/clackr'
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())
    New-Item -ItemType Directory $tmp | Out-Null
    try {
        $manifest = if ($PSScriptRoot) { Join-Path $PSScriptRoot 'Cargo.toml' }
        if ($manifest -and (Test-Path $manifest) -and (Select-String -Quiet '^name = "clackr"' $manifest)) {
            if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'building needs Rust: https://rustup.rs' }
            Write-Host 'building (about a minute)...'
            $target = Join-Path $PSScriptRoot 'target'
            cargo build --quiet --locked --release --manifest-path $manifest --target-dir $target
            if ($LASTEXITCODE -ne 0) { throw 'the build failed' }
            $new = Join-Path $target 'release\clackr.exe'
        } else {
            $base = "$repo/releases/latest/download"
            try { Invoke-WebRequest -UseBasicParsing "$base/SHA256SUMS" -OutFile "$tmp\SHA256SUMS" }
            catch { throw 'no release to download yet' }
            $line = Get-Content "$tmp\SHA256SUMS" | Where-Object { $_ -match '-x86_64-pc-windows-msvc\.zip$' } | Select-Object -First 1
            if (-not $line) { throw 'no build for Windows in this release' }
            $sum, $file = $line -split '\s+\*?', 2
            Write-Host "downloading $file..."
            Invoke-WebRequest -UseBasicParsing "$base/$file" -OutFile "$tmp\$file"
            if ((Get-FileHash "$tmp\$file" -Algorithm SHA256).Hash -ne $sum) { throw 'the download is damaged' }
            Expand-Archive "$tmp\$file" $tmp
            $new = Join-Path $tmp "$([IO.Path]::GetFileNameWithoutExtension($file))\clackr.exe"
        }
        & $new --version | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'that build does not run on this machine' }

        $bin = if ($env:CLACKR_BIN) { $env:CLACKR_BIN } else { Join-Path $env:LOCALAPPDATA 'Programs\clackr' }
        New-Item -ItemType Directory -Force $bin | Out-Null
        $exe = Join-Path $bin 'clackr.exe'
        # A running program cannot be overwritten, but it can be renamed.
        Remove-Item "$exe.old" -ErrorAction SilentlyContinue
        if (Test-Path $exe) { Move-Item $exe "$exe.old" }
        try { Copy-Item $new $exe }
        catch { if (Test-Path "$exe.old") { Move-Item -Force "$exe.old" $exe }; throw }
        Remove-Item "$exe.old" -ErrorAction SilentlyContinue
        Write-Host "installed $(& $exe --version) in $bin"

        if (-not $env:CLACKR_BIN) {
            # Read and written raw, so %VARIABLES% in it survive.
            $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
            $path = [string]$key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
            if (($path -split ';') -notcontains $bin) {
                $value = if ($path) { "$($path.TrimEnd(';'));$bin" } else { $bin }
                $key.SetValue('Path', $value, 'ExpandString')
                # Setting any variable tells other programs to look again.
                [Environment]::SetEnvironmentVariable('CLACKR_INSTALL', '1', 'User')
                [Environment]::SetEnvironmentVariable('CLACKR_INSTALL', $null, 'User')
            }
            $key.Close()
            if (($env:Path -split ';') -notcontains $bin) { $env:Path += ";$bin" }
        }
        Write-Host 'type:  clackr'
    } finally {
        Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
    }
}

Install-Clackr
