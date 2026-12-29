param(
  [Parameter(Mandatory = $true)] [string] $Dll,
  [switch] $Enabled,
  [switch] $IndependentPresenter
)

$ErrorActionPreference = 'Stop'
$path = (Resolve-Path -LiteralPath $Dll).Path
# TraceLogging stores these names in the PE's event metadata. Inspect actual
# linked bytes so a missing registration or an unintended inclusion fails.
$bytes = [System.IO.File]::ReadAllBytes($path)
$metadata = [System.Text.Encoding]::ASCII.GetString($bytes)
foreach ($marker in @('RabbitIME.TsfComposition', 'EnhancedPositionCorrection', 'CandidateBounds', 'CandidatePublish', 'CompositionStartRequested', 'CompositionStartResult', 'PendingUIReset', 'InlinePreeditWriteBegin', 'CommitWriteBegin', 'CommitWriteResult', 'CompositionTerminationDecision', 'EngineClearComposition', 'IpcSessionProbe', 'IpcReconnect', 'IpcInputAbandoned', 'IpcKeyResult')) {
  $present = $metadata.IndexOf($marker, [System.StringComparison]::Ordinal) -ge 0
  if ($present -ne $Enabled.IsPresent) {
    throw "Unexpected TSF diagnostic marker '$marker' in '$path': present=$present; expected=$($Enabled.IsPresent)"
  }
}
$coordinatesPresent = $metadata.IndexOf(' bounds_valid=', [System.StringComparison]::Ordinal) -ge 0
$coordinatesExpected = $Enabled.IsPresent -and $IndependentPresenter.IsPresent
if ($coordinatesPresent -ne $coordinatesExpected) {
  throw "Unexpected Rust presenter diagnostic coordinates in '$path': present=$coordinatesPresent; expected=$coordinatesExpected"
}
Write-Host "TSF diagnostics marker check passed: $path; enabled=$($Enabled.IsPresent); presenter=$($IndependentPresenter.IsPresent)"
