# Called by package/installation validation, never by ordinary unsigned tests.
function Assert-WeaselSignature([string]$File) {
  if ($env:WEASEL_SIGNING_REQUIRE_TRUST -ne '1') { return }
  if (!$env:WEASEL_SIGNING_CERT_THUMBPRINT) { throw 'Missing expected signing certificate.' }
  $signature = Get-AuthenticodeSignature -LiteralPath $File
  if ($signature.Status -ne 'Valid' -or
      $signature.SignerCertificate.Thumbprint -ine $env:WEASEL_SIGNING_CERT_THUMBPRINT -or
      !$signature.TimeStamperCertificate) {
    throw "Missing, invalid, wrong-signer or untimestamped Authenticode signature: $File ($($signature.Status))"
  }
}
