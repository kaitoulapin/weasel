
param(
  [Parameter(Mandatory = $true)]
  [ValidateSet('x64', 'arm64')]
  [string]$Arch,
  [Parameter(Mandatory = $true)]
  [ValidatePattern('^\d+\.\d+\.\d+\.\d+\.[0-9a-f]+$')]
  [string]$Version,
  [switch]$ExperimentalVelloGpu
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'AssertWeaselSignature.ps1')
$stem = "weasel-$Arch-$Version"
if ($ExperimentalVelloGpu) {
  if ($Arch -ne 'x64') { throw 'Experimental Vello GPU packages are x64 only' }
  $stem += '-independent-vello-gpu'
}
$archives = Join-Path $PSScriptRoot '..\output\archives'
$sevenZip = (Get-Command 7z.exe -ErrorAction SilentlyContinue).Source
if (!$sevenZip) {
  $sevenZip = @($env:ProgramFiles, [Environment]::GetEnvironmentVariable('ProgramFiles(x86)')) |
    Where-Object { $_ } | ForEach-Object { Join-Path $_ '7-Zip\7z.exe' } |
    Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
}
if (!$sevenZip -or !(Test-Path -LiteralPath $sevenZip -PathType Leaf)) { throw '7-Zip not found' }

function Assert-File([string]$Path) {
  if (!(Test-Path -LiteralPath $Path -PathType Leaf) -or (Get-Item -LiteralPath $Path).Length -eq 0) {
    throw "Missing or empty package file: $Path"
  }
}

function Assert-BundleManifest([string]$Root, [string]$Flavor) {
  $manifest = Join-Path $Root 'metadata\rabbit-bundle.manifest'
  Assert-File $manifest
  $lines = @(Get-Content -LiteralPath $manifest)
  if ($lines[0] -cne 'rabbit-bundle-v1') { throw 'Unknown bundle manifest version' }
  $expected = @{}
  foreach ($file in Get-ChildItem -LiteralPath (Join-Path $Root 'data') -File -Recurse) {
    $relative = $file.FullName.Substring($Root.Length + 1).Replace('\', '/')
    $expected[$relative] = $file.FullName
  }
  if ($Flavor -eq 'ice') {
    $expected['docs/COPYING-rime-ice.txt'] = Join-Path $Root 'docs/COPYING-rime-ice.txt'
  }
  if ($ExperimentalVelloGpu) {
    $expected['weasel-renderer.exe'] = Join-Path $Root 'weasel-renderer.exe'
  }
  $seen = @{}
  foreach ($line in ($lines | Select-Object -Skip 1)) {
    if ($line -notmatch '^([0-9a-f]{64})\t(.+)$') { throw "Malformed bundle manifest row: $line" }
    $hash, $relative = $Matches[1], $Matches[2]
    if (!$expected.ContainsKey($relative) -or $seen.ContainsKey($relative)) {
      throw "Unexpected or duplicate managed resource: $relative"
    }
    if ((Get-FileHash -LiteralPath $expected[$relative] -Algorithm SHA256).Hash -ine $hash) {
      throw "Bundle inventory hash differs: $relative"
    }
    $seen[$relative] = $true
  }
  if ($seen.Count -ne $expected.Count) { throw 'Bundle inventory omits packaged data' }
}

function Assert-Machine([string]$Path, [int]$Machine) {
  Assert-File $Path
  $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($Path))
  try {
    $reader.BaseStream.Position = 0x3c
    $reader.BaseStream.Position = $reader.ReadInt32()
    if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne $Machine) {
      throw "Wrong PE architecture: $Path"
    }
  } finally { $reader.Dispose() }
}

$machine = @{ x64 = 0x8664; arm64 = 0xaa64 }[$Arch]
$runtime = @('WeaselServer.exe', 'weasel-config.exe', 'rime.dll', 'WinSparkle.dll')
$runtime += 'weasel-config-ui.exe'
if ($ExperimentalVelloGpu) { $runtime += 'weasel-renderer.exe' }
$tsf = @{ 'weasel.dll' = 0x14c }
$tsf['weaselx64.dll'] = 0x8664
if ($Arch -eq 'arm64') { $tsf['weaselARM64.dll'] = 0xaa64 }
$temp = Join-Path ([IO.Path]::GetTempPath()) ("weasel-packages-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $temp | Out-Null
try {
  $symbolArchive = Join-Path $archives "$stem-symbols.7z"
  Assert-File $symbolArchive
  $symbolEntries = @(& $sevenZip l -slt $symbolArchive)
  if ($LASTEXITCODE) { throw "Cannot list symbols: $symbolArchive" }
  if (($symbolEntries -contains 'Path = weasel_renderer.pdb') -ne $ExperimentalVelloGpu.IsPresent) {
    throw 'Renderer symbols do not match the package variant'
  }
  $hashes = @{}
  foreach ($flavor in 'origin', 'ice') {
    $name = "$stem-$flavor-portable"
    $installer = Join-Path $archives "$stem-$flavor-installer.exe"
    $archive = Join-Path $archives "$name.7z"
    Assert-Machine ([IO.Path]::GetFullPath($installer)) 0x8664
    Assert-WeaselSignature $installer
    Assert-File $archive
    & $sevenZip x -y "-o$temp" $archive | Out-Null
    if ($LASTEXITCODE) { throw "Archive extraction failed: $archive" }
    $root = Join-Path $temp $name
    foreach ($file in $runtime) { Assert-Machine (Join-Path $root $file) $machine }
    foreach ($file in 'rime-install.exe', 'COPYING-plum-rs.txt', 'docs\COPYING-plum-rs.txt') {
      if (Test-Path -LiteralPath (Join-Path $root $file)) { throw "Retired scheme installer resource leaked into package: $file" }
    }
    if ($ExperimentalVelloGpu) {
      Assert-WeaselSignature (Join-Path $root 'weasel-renderer.exe')
      foreach ($file in 'weasel-renderer.exe', 'weasel-config-ui.exe') {
        $bytes = [IO.File]::ReadAllBytes((Join-Path $root $file))
        if ([Text.Encoding]::ASCII.GetString($bytes).IndexOf('Vello GPU (sparse strips)', [StringComparison]::Ordinal) -lt 0) {
          throw "Vello GPU backend missing from $file"
        }
      }
    } elseif (Test-Path -LiteralPath (Join-Path $root 'weasel-renderer.exe')) {
      throw 'Experimental renderer leaked into an ordinary package'
    }
    foreach ($file in $tsf.Keys) {
      Assert-Machine (Join-Path $root $file) $tsf[$file]
      & (Join-Path $PSScriptRoot 'TestTsfDiagnostics.ps1') -Dll (Join-Path $root $file)
    }
    if ($Arch -eq 'arm64') { Assert-File (Join-Path $root 'weaselARM64X.dll') }
    foreach ($file in @('WeaselServer.exe', 'weasel-config.exe', 'weasel-config-ui.exe', 'rime.dll') + @($tsf.Keys)) {
      Assert-WeaselSignature (Join-Path $root $file)
    }
    if ($Arch -eq 'arm64') { Assert-WeaselSignature (Join-Path $root 'weaselARM64X.dll') }
    foreach ($file in 'data\default.yaml', 'data\weasel.yaml', 'data\rabbit.yaml', 'data\opencc\s2t.json', 'install.bat', 'uninstall.bat') {
      Assert-File (Join-Path $root $file)
    }
    foreach ($file in 'LICENSE.txt', 'README.txt', 'README-UPSTREAM.txt', 'COPYING-FluentSystemIcons.txt') {
      Assert-File (Join-Path $root "docs\$file")
      if (Test-Path -LiteralPath (Join-Path $root $file)) { throw "Unexpected root document: $file" }
    }
    foreach ($file in 'rabbit-bundle.manifest', 'rabbit-update.txt', '.rabbit-bundle-installed.manifest') {
      if (Test-Path -LiteralPath (Join-Path $root $file)) { throw "Unexpected root metadata: $file" }
    }
    Assert-BundleManifest $root $flavor
    $identity = @(Get-Content -LiteralPath (Join-Path $root 'metadata\rabbit-update.txt'))
    $variant = if ($ExperimentalVelloGpu) { 'independent-vello-gpu' } else { 'classic' }
    if (($identity -join '|') -cne "rabbit-update-v1|$Arch|$flavor|$variant|portable") {
      throw "Incorrect portable update identity: $($identity -join '|')"
    }
    if (!(Select-String -LiteralPath (Join-Path $root 'data\default.yaml') -Pattern '^  page_size: 6(?:\s|$)' -Quiet)) {
      throw 'Rabbit six-candidate default is missing'
    }
    $quote = Join-Path $root 'data\lua\rabbit\smart_corner_quotes.lua'
    $ice = Join-Path $root 'data\rime_ice.schema.yaml'
    if ($flavor -eq 'ice') {
      Assert-File $quote
      Assert-File $ice
      foreach ($file in 'data\t9.schema.yaml', 'data\lua\t9_preedit.lua') {
        if (Test-Path -LiteralPath (Join-Path $root $file)) {
          throw "Mobile-only T9 resource leaked into Ice: $file"
        }
      }
      $defaultConfig = Join-Path $root 'data\default.yaml'
      if (Select-String -LiteralPath $defaultConfig -Pattern '^\s*-\s*schema:\s*t9(?:\s|$)' -Quiet) {
        throw 'Ice default.yaml still references T9'
      }
      Assert-File (Join-Path $root 'docs\COPYING-rime-ice.txt')
      if (!(Select-String -LiteralPath $ice -SimpleMatch 'lua_processor@*rabbit.smart_corner_quotes' -Quiet)) {
        throw 'Ice scheme missing Rabbit smart quotes'
      }
    } else {
      Assert-File (Join-Path $root 'data\luna_pinyin.schema.yaml')
      if ((Test-Path -LiteralPath $quote) -or (Test-Path -LiteralPath $ice)) {
        throw 'Ice data leaked into Origin'
      }
    }
    $shared = $runtime + @($tsf.Keys) + @('data\rabbit.yaml')
    if ($Arch -eq 'arm64') { $shared += 'weaselARM64X.dll' }
    foreach ($file in $shared) {
      $hash = (Get-FileHash -LiteralPath (Join-Path $root $file)).Hash
      if ($flavor -eq 'origin') { $hashes[$file] = $hash }
      elseif ($hashes[$file] -ne $hash) { throw "Flavors differ in common file: $file" }
    }
    Write-Output "$Arch $flavor package validated"
  }
} finally {
  $resolved = (Resolve-Path -LiteralPath $temp).Path
  $parent = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).Path.TrimEnd('\')
  if ([IO.Path]::GetDirectoryName($resolved).TrimEnd('\') -eq $parent -and
      [IO.Path]::GetFileName($resolved) -match '^weasel-packages-[0-9a-f]{32}$') {
    Remove-Item -LiteralPath $resolved -Recurse -Force
  }
}
