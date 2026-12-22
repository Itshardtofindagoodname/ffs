# Installs the latest ffs, or updates it:
#   irm https://raw.githubusercontent.com/Itshardtofindagoodname/ffs/main/install.ps1 | iex

& {
    $ErrorActionPreference = 'Stop'
    $release = 'https://github.com/Itshardtofindagoodname/ffs/releases/latest/download'
    $folder = Join-Path ([IO.Path]::GetTempPath()) "ffs-$([guid]::NewGuid())"
    [void](New-Item -ItemType Directory $folder)
    # On some networks a connection opens at once or never, so give up early and try again.
    function Save-File($address, $file) {
        curl.exe -q -fsSL --proto '=https' --connect-timeout 3 --retry 10 --retry-delay 1 -o $file $address
        if ($LASTEXITCODE) { throw "Could not download $address (curl said $LASTEXITCODE)." }
    }
    try {
        Save-File "$release/SHA256SUMS" "$folder\SHA256SUMS"
        $line = Get-Content "$folder\SHA256SUMS" | Where-Object { $_ -match '-windows-x64-setup\.exe$' } | Select-Object -First 1
        if (-not $line) { throw 'The latest release has no installer for Windows.' }
        $sum, $name = $line -split '\s+\*?', 2
        Write-Host "Downloading $name"
        $setup = Join-Path $folder $name
        Save-File "$release/$name" $setup
        if ((Get-FileHash $setup -Algorithm SHA256).Hash -ne $sum) { throw 'The download is damaged, nothing was installed.' }
        Write-Host 'Installing. Open ffs windows close.'
        # Installers before 1.1.1 cannot close an ffs that runs in the background.
        $exe = "$env:LOCALAPPDATA\Programs\ffs\ffs.exe"
        $old = Get-Process ffs -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }
        if ($old) {
            Start-Process $exe -ArgumentList 'quit' -Wait
            $old | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
        }
        $done = Start-Process $setup -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -Wait -PassThru
        if ($done.ExitCode) { throw "The installer failed with code $($done.ExitCode)." }
        Write-Host 'ffs is in the start menu. New terminals know the command ffs.'
    }
    finally {
        Remove-Item -Recurse -Force $folder -ErrorAction SilentlyContinue
    }
}
