param(
  [Parameter(Mandatory)]
  [ValidateSet('Prepare', 'Cleanup')]
  [string]$Action
)
$ErrorActionPreference = 'Stop'
# Do not modify a developer's certificate or trust store.
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
  throw 'Certificate provisioning is restricted to GitHub-hosted Actions runners.'
}

function Remove-SigningCertificate([string]$Thumbprint) {
  if ($Thumbprint -notmatch '^[0-9A-Fa-f]{40}$') { throw 'Invalid certificate thumbprint.' }
  $root = "Cert:\LocalMachine\Root\$Thumbprint"
  $my = "Cert:\CurrentUser\My\$Thumbprint"
  try {
    if (Test-Path -LiteralPath $root) { Remove-Item -LiteralPath $root -ErrorAction Stop }
  } finally {
    if (Test-Path -LiteralPath $my) { Remove-Item -LiteralPath $my -DeleteKey -ErrorAction Stop }
  }
}

if ($Action -eq 'Cleanup') {
  if ($env:WEASEL_SIGNING_CERT_THUMBPRINT) {
    Remove-SigningCertificate $env:WEASEL_SIGNING_CERT_THUMBPRINT
  }
  return
}

if (!$env:SIGNING_CERT_BASE64 -or !$env:SIGNING_CERT_PASSWORD) {
  throw 'Both signing certificate secrets are required for trusted builds.'
}
$pfx = Join-Path $env:RUNNER_TEMP ("rabbit-signing-" + [guid]::NewGuid().ToString('N') + '.pfx')
$thumbprint = $null
try {
  $bytes = [Convert]::FromBase64String($env:SIGNING_CERT_BASE64)
  try { [IO.File]::WriteAllBytes($pfx, $bytes) }
  finally { [Array]::Clear($bytes, 0, $bytes.Length) }
  $password = ConvertTo-SecureString $env:SIGNING_CERT_PASSWORD -AsPlainText -Force
  Remove-Item Env:\SIGNING_CERT_BASE64, Env:\SIGNING_CERT_PASSWORD

  # The project uses a single, self-signed code-signing certificate.
  # Reject other PFX contents before making any certificate-store changes.
  $data = Get-PfxData -FilePath $pfx -Password $password
  $certs = @($data.EndEntityCertificates)
  if ($certs.Count -ne 1 -or $data.OtherCertificates.Count -ne 0) {
    throw 'Expected a PFX containing exactly one signing certificate.'
  }
  $certificate = $certs[0]
  $candidate = $certificate.Thumbprint
  $eku = $certificate.Extensions | Where-Object { $_.Oid.Value -eq '2.5.29.37' }
  if ($certificate.Subject -cne $certificate.Issuer -or
      !$eku -or !($eku.EnhancedKeyUsages.Value -contains '1.3.6.1.5.5.7.3.3') -or
      $certificate.NotBefore -gt (Get-Date) -or $certificate.NotAfter -le (Get-Date)) {
    throw 'Expected a currently valid self-signed code-signing certificate.'
  }
  if ((Test-Path "Cert:\CurrentUser\My\$candidate") -or
      (Test-Path "Cert:\LocalMachine\Root\$candidate") -or
      (Test-Path "Cert:\CurrentUser\Root\$candidate")) {
    throw 'Signing certificate already exists on the runner; refusing to replace it.'
  }
  $thumbprint = $candidate
  $imported = @(Import-PfxCertificate -FilePath $pfx -Password $password -CertStoreLocation Cert:\CurrentUser\My)
  if ($imported.Count -ne 1 -or !$imported[0].HasPrivateKey -or $imported[0].Thumbprint -ne $thumbprint) {
    throw 'The PFX did not import the expected private signing key.'
  }

  # Trust only the public certificate on this disposable runner so that
  # WinVerifyTrust/SignTool can verify self-signed artifacts strictly.
  $public = [Security.Cryptography.X509Certificates.X509Certificate2]::new($certificate.RawData)
  $root = [Security.Cryptography.X509Certificates.X509Store]::new('Root', 'LocalMachine')
  try {
    $root.Open([Security.Cryptography.X509Certificates.OpenFlags]::ReadWrite)
    $root.Add($public)
  } finally { $root.Dispose(); $public.Dispose() }

  "WEASEL_SIGNING_CERT_THUMBPRINT=$thumbprint" >> $env:GITHUB_ENV
  "WEASEL_SIGNING_REQUIRE_TRUST=1" >> $env:GITHUB_ENV
  Write-Output "Prepared signing certificate $thumbprint"
} catch {
  if ($thumbprint) { Remove-SigningCertificate $thumbprint }
  throw
} finally {
  if (Test-Path -LiteralPath $pfx) { Remove-Item -LiteralPath $pfx -Force }
  if ($password) { $password.Dispose() }
}
