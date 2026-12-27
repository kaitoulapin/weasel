param(
  [Parameter(Mandatory = $true)] [string] $Dll,
  [switch] $Enabled
)

$ErrorActionPreference = 'Stop'
$path = (Resolve-Path -LiteralPath $Dll).Path
# TraceLogging stores these names in the PE's event metadata. Inspect actual
# linked bytes so a missing registration or an unintended inclusion fails.
$bytes = [System.IO.File]::ReadAllBytes($path)
$metadata = [System.Text.Encoding]::ASCII.GetString($bytes)
foreach ($marker in @('RabbitIME.TsfComposition', 'EnhancedPositionCorrection', 'CandidateBounds', 'CandidatePublish')) {
  $present = $metadata.IndexOf($marker, [System.StringComparison]::Ordinal) -ge 0
  if ($present -ne $Enabled.IsPresent) {
    throw "Unexpected TSF diagnostic marker '$marker' in '$path': present=$present; expected=$($Enabled.IsPresent)"
  }
}
Write-Host "TSF diagnostics marker check passed: $path; enabled=$($Enabled.IsPresent)"
