# Installs teji on 64-bit Windows from its GitHub releases. It needs no administrator rights.
# $env:TEJI_VERSION picks a version and $env:TEJI_INSTALL_DIR a folder.
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue' # Drawing the bar slows Windows PowerShell's downloads.

    $releases = if ($env:TEJI_RELEASES) { $env:TEJI_RELEASES } else { 'https://github.com/Anny26022/teji/releases' }
    $dir = if ($env:TEJI_INSTALL_DIR) { $env:TEJI_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'Programs\teji' }
    $dir = [IO.Path]::GetFullPath($dir)
    $version = $env:TEJI_VERSION
    if (-not $version) {
        $version = (Invoke-RestMethod 'https://api.github.com/repos/Anny26022/teji/releases/latest').tag_name
    }
    $version = $version.TrimStart('v')

    $tmp = Join-Path ([IO.Path]::GetTempPath()) "teji-$([guid]::NewGuid())"
    New-Item -ItemType Directory $tmp | Out-Null
    try {
        $file = "teji-$version-x86_64-pc-windows-msvc.zip"
        foreach ($name in $file, 'checksums.txt') {
            Invoke-WebRequest "$releases/download/v$version/$name" -OutFile (Join-Path $tmp $name) -UseBasicParsing
        }
        $actual = (Get-FileHash (Join-Path $tmp $file) -Algorithm SHA256).Hash
        $line = "^$actual\s+\*?$([regex]::Escape($file))\s*$"
        if (-not (Select-String -Path (Join-Path $tmp 'checksums.txt') -Pattern $line -Quiet)) {
            throw "$file does not match its checksum. Nothing was installed."
        }
        Expand-Archive (Join-Path $tmp $file) (Join-Path $tmp 'files')
        if (Test-Path -LiteralPath (Join-Path $dir 'teji.exe') -PathType Container) {
            throw "$dir\teji.exe is a folder. Move it away, or set TEJI_INSTALL_DIR to another folder."
        }
        New-Item -ItemType Directory $dir -Force | Out-Null
        Copy-Item (Join-Path $tmp 'files\teji.exe') $dir -Force
    }
    finally {
        Remove-Item $tmp -Recurse -Force
    }

    Write-Output "Installed teji $version to $dir\teji.exe"
    $path = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (($path -split ';') -notcontains $dir) {
        [Environment]::SetEnvironmentVariable('Path', "$path;$dir".TrimStart(';'), 'User')
        $env:Path += ";$dir"
        Write-Output 'Added it to your PATH.'
    }
}
