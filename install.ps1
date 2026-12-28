# Installs the latest ffs, or updates it:
#   irm https://raw.githubusercontent.com/Itshardtofindagoodname/ffs/main/install.ps1 | iex

& {
    $ErrorActionPreference = 'Stop'
    $releases = 'https://github.com/Itshardtofindagoodname/ffs/releases'
    $folder = Join-Path ([IO.Path]::GetTempPath()) "ffs-$([guid]::NewGuid())"
    [void](New-Item -ItemType Directory $folder)
    # On some networks a connection opens at once or never, so give up early and try again.
    function Save-File($address, $file) {
        curl.exe -q -fsSL --proto '=https' --connect-timeout 3 --retry 10 --retry-delay 1 -o $file $address
        if ($LASTEXITCODE) { throw "Could not download $address (curl said $LASTEXITCODE)." }
    }
    try {
        # The newest release may still wait for its Windows files. Then it is the one before.
        Save-File "$releases.atom" "$folder\feed"
        $line = $null
        foreach ($tag in [regex]::Matches((Get-Content -Raw "$folder\feed"), '/releases/tag/(v[\d.]+)"')) {
            $release = "$releases/download/$($tag.Groups[1].Value)"
            curl.exe -q -fsL --proto '=https' --connect-timeout 3 --retry 10 --retry-delay 1 -o "$folder\SHA256SUMS" "$release/SHA256SUMS"
            if ($LASTEXITCODE -eq 22) { continue }
            if ($LASTEXITCODE) { throw "Could not download $release/SHA256SUMS (curl said $LASTEXITCODE)." }
            $line = Get-Content "$folder\SHA256SUMS" | Where-Object { $_ -match '-windows-x64-setup\.exe$' } | Select-Object -First 1
            if ($line) { break }
        }
        if (-not $line) { throw 'Found no release with an installer for Windows.' }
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
