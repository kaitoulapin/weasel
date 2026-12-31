#!/usr/bin/env bash
if [[ "$KIND" == tag ]]; then
  awk -v marker="<a name=\"$TAG\"></a>" '
    index($0, marker) { found=1; next }
    found && /<a name="/ { exit }
    found { print }
    END { if (!found) exit 1 }
  ' CHANGELOG.md > release-notes.md
  gh release create "$TAG" artifacts/weasel-* --verify-tag --draft --notes-file release-notes.md
else
  mkdir nightly
  cp artifacts/weasel-*-origin-installer.exe nightly/weasel-latest-installer.exe
  cp artifacts/weasel-*-symbols.7z nightly/debug_symbols.7z
  cp artifacts/weasel-*-origin-portable.7z nightly/weasel-latest-portable-x64.7z
  if gh release view latest >/dev/null 2>&1; then
    git push --force origin HEAD:refs/tags/latest
    gh release upload latest nightly/* --clobber
  else
    gh release create latest nightly/* --target "$GITHUB_SHA" --prerelease --title "Nightly Build"
  fi
fi
