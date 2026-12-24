#!/usr/bin/env pwsh
param(
  [Parameter(Mandatory = $true)] [string]$tag,
  [string]$basetag,
  [switch]$updatelog
)

$ErrorActionPreference = 'Stop'
# update change log, work like clog-cli
function update_changelog {
  param( [string]$new_tag, [string]$old_tag)
  $commits = git log "$old_tag..HEAD" --pretty=format:"%s ([%an](https://github.com/rime/weasel/commit/%H))";
  # group commit logs
  $groupedCommits = @{
    build = @(); ci = @(); fix = @(); feat = @(); docs = @(); style = @();
    refactor = @(); test = @(); chore = @(); commit = @();
  };
  $groupedTitle = @{
    build = "Builds";
    ci = "Continuous Integration";
    fix = "Bug Fixes";
    feat = "Features";
    docs = "Documents";
    style = "Code Style";
    refactor = "Code Refactor";
    test = "Tests";
    chore = "Chores";
    commit = "Commits";
  };
  foreach ($commit in $commits) {
    if ($commit -match "^((?i)(build|ci|fix|feat|docs|style|refactor|test|chore)(\([^\)]+\))?):") {
      $prefix = $matches[2].ToLower();
      $groupedCommits[$prefix] += $commit;
    } else {
      $groupedCommits["commit"] += $commit;
    }
  }
  $changelog = "";
  foreach ($group in $groupedCommits.Keys) {
    if ($groupedCommits[$group].Count -gt 0) {
      $changelog += "`n#### " + $groupedTitle[$group] + "`n"
        foreach ($commit in $groupedCommits[$group]) {
          $msg = $commit -replace "^" + $group + ":", '';
          $changelog += "* $msg`n";
        }
    }
  }
  $currentDateTime = Get-Date -Format "yyyy-MM-dd";
  $fileContent = Get-Content -Path "CHANGELOG.md" -Raw -Encoding UTF8;
  $contentAdd = "<a name=`"$new_tag`"></a>`n" ;
  $contentAdd += "## [$new_tag](https://github.com/rime/weasel/compare/$old_tag...$new_tag)($currentDateTime)`n" ;
  # if $new_tag.txt exists, add the content to changelog
  $new_tag_file = "$new_tag.txt";
  if (Test-Path -Path $new_tag_file) {
    $new_tag_content = Get-Content -Path $new_tag_file -Raw -Encoding UTF8;
    $contentAdd += "`n" + $new_tag_content + "`n";
  }

  $contentAdd += $changelog;
  Write-Host "`n" + $contentAdd + "`n"
  $fileContent = $contentAdd + "`n" + $fileContent;
  $fileContent | Out-File -FilePath "CHANGELOG.md" -NoNewline -Encoding UTF8;
}
# replace string with regex pat
function replace_str {
  param( [string]$filePath, [string]$pat_orig, [string]$pat_replace)
  $fileContent = Get-Content -Path $filePath -Raw;
  $fileContent = [regex]::Replace($fileContent, $pat_orig, $pat_replace)
  $fileContent | Out-File -FilePath $filePath -NoNewline;
}
# update xml file
function update_xml {
  param([string]$filePath, [string]$tag)
  $CurrentCulture = [System.Globalization.CultureInfo]::InvariantCulture
  $localTime = Get-Date
  $currentDateTime = $localTime.ToString("ddd, dd MMM yyyy HH:mm:ss zz00")
  replace_str -filePath "$filePath" -pat_orig "\d+\.\d+\.\d+" -pat_replace $tag
  replace_str -filePath "$filePath" `
    -pat_orig "(?<=<sparkle:releaseNotesLink>)[^>]*(?=</sparkle:releaseNotesLink>)" `
    -pat_replace "https://rime.github.io/release/weasel/"
  replace_str -filePath "$filePath" `
    -pat_orig "(?<=<pubDate>).*?(?=</pubDate>)" -pat_replace "$currentDateTime"
  Write-Host "$filePath updated"
}

# Prepare release metadata without committing or tagging the user's work.
Push-Location (Join-Path $PSScriptRoot '..')
try {
  $oldVersion = (Get-Content VERSION -Raw).Trim()
  if ($tag -notmatch '^(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})$' -or
      ($tag.Split('.') | Where-Object { [int]$_ -gt 65535 }) -or
      [version]$tag -le [version]$oldVersion) {
    throw "Expected a version greater than $oldVersion with three unsigned 16-bit components."
  }
  if (-not $basetag) { $basetag = $oldVersion }
  if ($updatelog) {
    git rev-parse --verify "refs/tags/$basetag" | Out-Null
    if ($LASTEXITCODE) { throw "Unknown base tag: $basetag" }
  }
  Set-Content VERSION $tag
  xmake sync-version
  if ($LASTEXITCODE) {
    Set-Content VERSION $oldVersion
    throw 'Could not sync the Cargo workspace version.'
  }
  update_xml -filePath 'update/appcast.xml' -tag $tag
  update_xml -filePath 'update/testing-appcast.xml' -tag $tag
  if ($updatelog) { update_changelog -new_tag $tag -old_tag $basetag }
}
finally {
  Pop-Location
}