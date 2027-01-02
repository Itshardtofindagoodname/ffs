# ffs shell integration for PowerShell (OSC 133 and 7).

if ($global:FfsShell) { return }
$global:FfsShell = @{ Prompt = $function:prompt; ReadLine = $function:PSConsoleHostReadLine; Ran = $false; Settings = $env:FFS_SETTINGS; Key = "ffs=$env:FFS_KEY$([char]7)" }
# With the key ffs knows that a mark is ours and not part of some text, so no program gets to see it.
Remove-Item Env:\FFS_SETTINGS, Env:\FFS_KEY -ErrorAction Ignore

# Whether ffs hides the prompt above a box of its own. Read each time, the setting may change.
function global:Test-FfsBox {
    $file = $global:FfsShell.Settings
    -not ($file -and [IO.File]::Exists($file) -and [IO.File]::ReadAllText($file) -match '(?m)^\s*input\s*=\s*["'']inline')
}

# The prompt that was chosen in ffs. Not with &, that reads the answer in the code page of the console.
function global:Get-FfsPrompt($exit, $ran) {
    $took = 0
    $last = if ($ran) { Get-History -Count 1 }
    if ($last) { $took = [int64]($last.EndExecutionTime - $last.StartExecutionTime).TotalMilliseconds }
    try {
        $start = New-Object Diagnostics.ProcessStartInfo $env:FFS_EXE, "--prompt pwsh $exit $took $([Console]::WindowWidth)"
        $start.UseShellExecute = $false
        $start.CreateNoWindow = $true
        $start.RedirectStandardOutput = $true
        $start.StandardOutputEncoding = [Text.Encoding]::UTF8
        $start.WorkingDirectory = $ExecutionContext.SessionState.Path.CurrentFileSystemLocation.ProviderPath
        $process = [Diagnostics.Process]::Start($start)
        $process.StandardOutput.ReadToEnd()
    } catch { }
}

function global:prompt {
    # Must be read first.
    $ok = $?
    $code = $global:LASTEXITCODE
    $ffs = $global:FfsShell
    $marks = ''
    if ($ffs.Ran) {
        $exit = if ($ok) { 0 } elseif ($code) { $code } else { 1 }
        $marks = "$([char]27)]133;D;$exit;$($ffs.Key)"
        $ffs.Ran = $false
    } else { $exit = 0 }
    $folder = $ExecutionContext.SessionState.Path.CurrentFileSystemLocation.ProviderPath
    $folder = [uri]::EscapeDataString($folder.Replace('\', '/').TrimStart('/')).Replace('%2F', '/').Replace('%3A', ':')
    [Console]::Write("$marks$([char]27)]7;file:///$folder#$($ffs.Key)$([char]27)]133;A;$($ffs.Key)")

    $global:LASTEXITCODE = $code
    if (-not $ok) { Write-Error 'ffs' -ErrorAction Ignore }
    $text = (& $ffs.Prompt) -join ''
    $global:LASTEXITCODE = $code
    # PSReadLine loses its place for good when a prompt wraps in a narrow pane, and then types over it.
    if (-not $text -or (Test-FfsBox)) { $text = 'PS> ' }
    elseif ($env:FFS_PROMPT -and [IO.File]::Exists($env:FFS_PROMPT)) {
        $own = Get-FfsPrompt $exit $marks
        if ($own) {
            $text = $own
            # The code page of the console has no icons.
            if ([Console]::OutputEncoding.CodePage -ne 65001) { [Console]::OutputEncoding = New-Object Text.UTF8Encoding $false }
            # Else PSReadLine draws the input over the first line after a resize.
            Set-PSReadLineOption -ExtraPromptLineCount ($text.Split("`n").Count - 1)
        }
    }
    $ffs.Lines = $text.Split("`n").Count - 1
    "$text$([char]27)]133;B;$($ffs.Key)"
}

# ffs pastes several lines with this key, so that they do not run one by one.
if (-not (Get-PSReadLineKeyHandler -Bound | Where-Object Key -eq 'Ctrl+v')) { Set-PSReadLineKeyHandler -Chord Ctrl+v -Function Paste }

# PowerShell does not wait for GUI programs unless their output is piped.
if ($env:FFS_EXE) {
    function global:ffs {
        # These have to see that this is a terminal. PowerShell waits for ffs.com by itself.
        $cli = [IO.Path]::ChangeExtension($env:FFS_EXE, 'com')
        if ($args[0] -in 'ssh', 'local') { & $(if (Test-Path -LiteralPath $cli) { $cli } else { $env:FFS_EXE }) @args }
        else { & $env:FFS_EXE @args 2>&1 | Out-Host }
    }
}

# aniterm draws its own effects, ffs already does that.
if (Test-Path Function:\Invoke-AnitermRun) {
    function global:Invoke-AnitermRun([string]$Kind, [scriptblock]$Action) { & $Action }
    function global:Invoke-AnitermCursor([string]$Function, $Key, $Arg) { [Microsoft.PowerShell.PSConsoleReadLine]::$Function($Key, $Arg) }
    function global:Test-AnitermParticles { $false }
    function global:Show-AnitermHint { }
}

# Moves the spare shell to another folder.
if ($env:FFS_GO) {
    $global:FfsShell.Go = $env:FFS_GO
    Remove-Item Env:\FFS_GO
    Set-PSReadLineKeyHandler -Chord F20 -BriefDescription FfsGo -ScriptBlock {
        $ffs = $global:FfsShell
        if (-not [IO.File]::Exists($ffs.Go)) { return }
        Set-Location -LiteralPath ([IO.File]::ReadAllText($ffs.Go))
        [IO.File]::Delete($ffs.Go)
        $top = [Math]::Max(0, [Console]::CursorTop - $ffs.Lines)
        [Console]::SetCursorPosition(0, $top)
        [Console]::Write("$([char]27)[J")
        [Microsoft.PowerShell.PSConsoleReadLine]::InvokePrompt($null, $top)
    }
}

if ($global:FfsShell.ReadLine) {
    function global:PSConsoleHostReadLine {
        $line = & $global:FfsShell.ReadLine
        if ("$line".Trim()) {
            $text = if ($line.Length -lt 8000) { ';cmdline_url=' + [uri]::EscapeDataString($line) }
            [Console]::Write("$([char]27)]133;C$text;$($global:FfsShell.Key)")
            $global:FfsShell.Ran = $true
        }
        $line
    }
}
