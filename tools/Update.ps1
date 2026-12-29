# Embedded by needle-desktop. No downloaded scripts or release notes are executed.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$manual = $env:NEEDLE_UPDATE_MANUAL -eq '1'
function Show-NeedleStatus([string]$message) {
    Add-Type -AssemblyName System.Windows.Forms
    [void][Windows.Forms.MessageBox]::Show($message,'Needle updates')
}

function Get-NeedleUpdate($release, [version]$installed) {
    if ($release.draft -or $release.prerelease -or $release.tag_name -cnotmatch '^v([0-9]+\.[0-9]+\.[0-9]+)$') {throw 'Unexpected release format.'}
    $version = $Matches[1]
    if ([version]$version -le $installed) {return}
    $name = "Needle-v$version-windows-x64.zip"
    $url = "https://github.com/Zeen1th/needle/releases/download/v$version/$name"
    $asset = @($release.assets | Where-Object { $_.name -ceq $name -and $_.browser_download_url -ceq $url })
    if ($asset.Count -ne 1 -or $asset[0].digest -notmatch '^sha256:([a-f0-9]{64})$' -or $asset[0].size -gt 20971520) {throw 'Missing or invalid GitHub asset digest.'}
    [pscustomobject]@{Version=$version; Url=$url; Hash=$Matches[1]}
}

function Save-NeedleBinaries($update, $folder) {
    $archive = Join-Path $folder 'release.zip'
    Invoke-WebRequest -UseBasicParsing -TimeoutSec 120 -Uri $update.Url -OutFile $archive
    if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $update.Hash) {throw 'The download checksum does not match.'}
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead($archive)
    try {
        foreach ($name in 'Needle Search.exe','needle.exe') {
            $entry = $zip.GetEntry($name)
            if (!$entry -or !$entry.Length -or $entry.Length -gt 20971520) {throw 'Unexpected ZIP contents.'}
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,(Join-Path $folder $name))
        }
    } finally { $zip.Dispose() }
    if ((Get-Item -LiteralPath (Join-Path $folder 'Needle Search.exe')).VersionInfo.FileVersion -ne $update.Version) {throw 'Version mismatch.'}
}

function Install-NeedleUpdate($update) {
    $exe = $env:NEEDLE_UPDATE_EXE
    $base = Split-Path -Parent $exe
    $launcher = Get-Process -Id ([int]$env:NEEDLE_UPDATE_PID)
    if ($launcher.Path -ne $exe -or (Split-Path -Leaf $exe) -ne 'Needle Search.exe') {throw 'Update the installed copy of Needle from the Windows ZIP.'}
    $names = @('Needle Search.exe')
    $cli = Join-Path $base 'needle.exe'
    if (Test-Path -LiteralPath $cli) {
        if ((Get-Item -LiteralPath $cli).Length -gt 20971520 -or ![Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($cli)).Contains('needle serve [--live|--count]')) {throw 'Update the desktop and CLI together from the Windows ZIP.'}
        $names += 'needle.exe'
    }
    $stage = Join-Path $base ('.needle-update-' + [guid]::NewGuid().ToString('N'))
    [void][IO.Directory]::CreateDirectory($stage)
    $changed = @()
    $keep = $false
    try {
        Save-NeedleBinaries $update $stage
        if ($launcher.HasExited) {throw 'The running copy changed. Please retry.'}
        $stop = Start-Process -FilePath $exe -ArgumentList '--quit' -WindowStyle Hidden -PassThru -Wait
        if ($stop.ExitCode -ne 0 -or !$launcher.WaitForExit(10000)) {throw 'Close Needle settings and try again.'}
        try {
            foreach ($name in $names) {
                [IO.File]::Replace((Join-Path $stage $name),(Join-Path $base $name),(Join-Path $stage "$name.bak"))
                $changed += $name
            }
            $new = Start-Process -FilePath $exe -ArgumentList '--background' -WindowStyle Hidden -PassThru
            if ($new.WaitForExit(1500)) {throw 'Updated launcher stopped.'}
        } catch {
            $keep = $true
            foreach ($name in $changed) {
                [IO.File]::Replace((Join-Path $stage "$name.bak"),(Join-Path $base $name),(Join-Path $stage "$name.failed"))
            }
            $keep = $false
            Start-Process -FilePath $exe -ArgumentList '--background' -WindowStyle Hidden
            throw
        }
    } finally {
        if (!$keep) {
            foreach ($name in 'release.zip','Needle Search.exe','needle.exe','Needle Search.exe.bak','needle.exe.bak','Needle Search.exe.failed','needle.exe.failed') {
                [IO.File]::Delete((Join-Path $stage $name))
            }
            [IO.Directory]::Delete($stage,$false)
        }
    }
}
if ($MyInvocation.InvocationName -eq '.') {return}
try {
    if (!$env:NEEDLE_UPDATE_EXE) {throw 'Use Check for updates in Needle.'}
    $release = Invoke-RestMethod -UseBasicParsing -TimeoutSec 25 -Uri 'https://api.github.com/repos/Zeen1th/needle/releases/latest' -UserAgent 'Needle-Update'
    $update = Get-NeedleUpdate $release ([version]$env:NEEDLE_UPDATE_VERSION)
    if (!$update) {
        if ($manual) {Show-NeedleStatus 'Needle is up to date.'}
        return
    }
    $manual = $true
    Add-Type -AssemblyName System.Windows.Forms
    $text = "Download and install Needle $($update.Version) from Zeen1th/needle on GitHub? The executables are unsigned. Needle will verify the archive checksum and restart."
    if ([Windows.Forms.MessageBox]::Show($text,'Needle update','YesNo','Question','Button2') -eq 'Yes') {
        Install-NeedleUpdate $update
        Show-NeedleStatus "Needle $($update.Version) is running."
    }
} catch {
    if ($manual) {Show-NeedleStatus "Needle could not update. $($_.Exception.Message)"}
    exit 1
}
