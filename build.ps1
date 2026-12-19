param(
    [string] $FlutterRoot,
    [string] $PubCache,
    [switch] $Offline,
    [switch] $Run
)
$ErrorActionPreference = 'Stop'
$oldPath = $env:Path
$oldCache = $env:PUB_CACHE
$oldLocal = $env:LOCALAPPDATA
Push-Location $PSScriptRoot
try {
    if ($FlutterRoot) {
        $env:Path = (Join-Path $FlutterRoot 'bin') + ';' + $oldPath
    }
    if ($PubCache) {
        $env:PUB_CACHE = $PubCache
        # Keep the analysis server on the same volume as a migrated Pub cache.
        if ((Split-Path $PubCache -Leaf) -eq 'Cache' -and
            (Split-Path (Split-Path $PubCache) -Leaf) -eq 'Pub') {
            $env:LOCALAPPDATA = Split-Path (Split-Path $PubCache)
        }
    }
    $pubArgs = @('pub', 'get')
    if ($Offline) { $pubArgs += '--offline' }
    & flutter @pubArgs
    if ($LASTEXITCODE -ne 0) { throw 'flutter pub get failed' }
    & flutter build windows --release --no-pub
    if ($LASTEXITCODE -ne 0) { throw 'Windows build failed' }
    $runner = Join-Path $PSScriptRoot 'build\windows\x64\runner\Release\cnc.exe'
    if ($Run) { Start-Process -FilePath $runner }
} finally {
    $env:Path = $oldPath
    $env:PUB_CACHE = $oldCache
    $env:LOCALAPPDATA = $oldLocal
    Pop-Location
}
