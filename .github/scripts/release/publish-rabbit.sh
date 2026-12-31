#!/usr/bin/env bash
shopt -s nullglob
assets=()
for arch in x64 arm64; do
  stem="weasel-$arch-$ARTIFACT_VERSION"
  for flavor in origin ice; do
    for suffix in installer.exe portable.7z; do
      asset="artifacts/$arch/$stem-$flavor-$suffix"
      test -s "$asset"
      assets+=("$asset")
    done
  done
  asset="artifacts/$arch/$stem-symbols.7z"
  test -s "$asset"
  assets+=("$asset")
done
[[ ${#assets[@]} -eq 10 ]]

feeds=(appcasts/appcast-*.xml)
if [[ "$KIND" == branch ]]; then
  [[ ${#feeds[@]} -eq 12 ]]
else
  [[ ${#feeds[@]} -eq 8 ]]
fi

notes=$(printf 'Rabbit librime revision: `%s`\n\nOrigin bundles the original Weasel schemas; Ice bundles Rime Ice with Rabbit smart quotes. Each architecture includes an installer, a portable archive, and shared debug symbols. x86 remains a CI-only build target; ARM64 requires Windows 11 24H2 or later.' "$LIBRIME_REVISION")

if [[ "$KIND" == branch ]]; then
  # Older, slower runs must not overwrite a newer main-branch build.
  main_sha=$(gh api "repos/$GITHUB_REPOSITORY/git/ref/heads/rabbit-ime" --jq '.object.sha')
  if [[ "$main_sha" != "$GITHUB_SHA" ]]; then
    echo "Skipping stale Nightly build: main is now $main_sha"
    exit 0
  fi

  # Experimental assets are exclusive to the rolling x64 Nightly.
  stem="weasel-x64-$ARTIFACT_VERSION-independent-vello-gpu"
  for flavor in origin ice; do
    for suffix in installer.exe portable.7z; do
      asset="artifacts/x64-experimental/$stem-$flavor-$suffix"
      test -s "$asset"
      assets+=("$asset")
    done
  done
  asset="artifacts/x64-experimental/$stem-symbols.7z"
  test -s "$asset"
  assets+=("$asset")
  [[ ${#assets[@]} -eq 15 ]]

  tag=latest
  title="Rabbit IME Nightly Build"
  notes=$(printf 'Rolling build of rabbit-ime at `%s`.\n\n%s\n\nThe x64 independent-vello-gpu assets are optional experimental builds with independent rendering and the Vello GPU (sparse strips) backend. Ordinary assets remain non-experimental.' "$GITHUB_SHA" "$notes")
  # Like upstream's automatic release notes, group conventional
  # commits by type. Always compare against the last reachable stable
  # tag, never the moving latest tag (which loses earlier changes).
  base=
  if previous=$(git describe --tags --abbrev=0 --match '*-rabbit.*' "$GITHUB_SHA"); then
    base="$previous"
  elif previous=$(git describe --tags --abbrev=0 --match '[0-9]*.[0-9]*.[0-9]*' --exclude '*[^0-9.]*' "$GITHUB_SHA"); then
    base="$previous"
  fi
  range="$GITHUB_SHA"
  if [[ -n "$base" ]]; then
    range="$base..$GITHUB_SHA"
  fi
  # Keep the release body bounded even on a new/far-ahead branch.
  count=$(git rev-list --count --no-merges "$range")
  git log --no-merges --max-count=200 --format='%H%x09%s' "$range" > nightly-commits.txt
  declare -A changes=()
  groups=("Features" "Bug Fixes" "Performance" "Refactoring" "Documentation" "Tests" "Build & CI" "Other Changes")
  conventional='^([[:alpha:]]+)(\([^)]*\))?(!)?:[[:space:]]*(.*)$'
  while IFS=$'\t' read -r sha subject; do
    group="Other Changes"
    entry="$subject"
    if [[ "$subject" =~ $conventional ]]; then
      type="${BASH_REMATCH[1]}"
      scope="${BASH_REMATCH[2]}"
      breaking="${BASH_REMATCH[3]}"
      entry="${BASH_REMATCH[4]}"
      case "$type" in
        feat) group="Features" ;;
        fix) group="Bug Fixes" ;;
        perf) group="Performance" ;;
        refactor) group="Refactoring" ;;
        docs) group="Documentation" ;;
        test) group="Tests" ;;
        build|ci) group="Build & CI" ;;
        *) entry="$subject" ;;
      esac
      if [[ "$group" != "Other Changes" && -n "$scope" ]]; then
        entry="**${scope:1:-1}**: $entry"
      fi
      if [[ -n "$breaking" ]]; then
        entry="**BREAKING:** $entry"
      fi
    fi
    printf -v line -- '- %s ([%s](https://github.com/%s/commit/%s))\n' "$entry" "${sha:0:8}" "$GITHUB_REPOSITORY" "$sha"
    changes["$group"]="${changes[$group]-}$line"
  done < nightly-commits.txt
  {
    printf '%s\n\n## Changelog\n\n' "$notes"
    if [[ "$count" -eq 0 ]]; then
      printf 'No commits since the last stable release.\n\n'
    else
      if (( count > 200 )); then
        printf 'Showing the most recent 200 of %s non-merge commits.\n\n' "$count"
      fi
      for group in "${groups[@]}"; do
        if [[ -n "${changes[$group]-}" ]]; then
          printf '### %s\n%s\n' "$group" "${changes[$group]}"
        fi
      done
    fi
    if [[ -n "$base" ]]; then
      printf '**Full Changelog**: https://github.com/%s/compare/%s...%s\n' "$GITHUB_REPOSITORY" "$base" "$GITHUB_SHA"
    else
      printf '**Full History**: https://github.com/%s/commits/%s\n' "$GITHUB_REPOSITORY" "$GITHUB_SHA"
    fi
  } > nightly-notes.md

  old_assets=()
  release_exists=false
  if gh release view "$tag" --repo "$GITHUB_REPOSITORY" --json isDraft,isPrerelease,assets > nightly-release.json 2> nightly-release.error; then
    # Never repurpose a stable or draft release as Nightly.
    jq -e '.isPrerelease and (.isDraft | not)' nightly-release.json >/dev/null
    mapfile -t old_assets < <(jq -r '.assets[].name' nightly-release.json)
    release_exists=true
    # Installers must exist before a replacement feed can refer to them.
    gh release upload "$tag" "${assets[@]}" --repo "$GITHUB_REPOSITORY" --clobber
    gh release upload "$tag" "${feeds[@]}" --repo "$GITHUB_REPOSITORY" --clobber
  elif ! grep -Fxq "release not found" nightly-release.error; then
    cat nightly-release.error >&2
    exit 1
  fi

  # The fork may already have an inherited upstream latest tag but no release.
  if gh api "repos/$GITHUB_REPOSITORY/git/ref/tags/$tag" >/dev/null 2>&1; then
    gh api --method PATCH "repos/$GITHUB_REPOSITORY/git/refs/tags/$tag" \
      -f sha="$GITHUB_SHA" -F force=true >/dev/null
  else
    gh api --method POST "repos/$GITHUB_REPOSITORY/git/refs" \
      -f ref="refs/tags/$tag" -f sha="$GITHUB_SHA" >/dev/null
  fi

  assets+=("${feeds[@]}")
  if [[ "$release_exists" == true ]]; then
    # New assets and feeds are uploaded before old versions are removed.
    for old in "${old_assets[@]}"; do
      keep=false
      for asset in "${assets[@]}"; do
        if [[ "$old" == "${asset##*/}" ]]; then
          keep=true
          break
        fi
      done
      if [[ "$keep" == false ]]; then
        gh release delete-asset "$tag" "$old" --repo "$GITHUB_REPOSITORY" --yes
      fi
    done
    gh release edit "$tag" --repo "$GITHUB_REPOSITORY" --title "$title" \
      --notes-file nightly-notes.md --prerelease --latest=false
  else
    gh release create "$tag" "${assets[@]}" --repo "$GITHUB_REPOSITORY" \
      --verify-tag --title "$title" --notes-file nightly-notes.md --draft --prerelease --latest=false
    gh release edit "$tag" --repo "$GITHUB_REPOSITORY" --draft=false --prerelease --latest=false
  fi
  exit 0
fi

notes_start=()
if previous=$(git describe --tags --abbrev=0 --match '*-rabbit.*' --exclude "$TAG" HEAD); then
  notes_start=(--notes-start-tag "$previous")
elif previous=$(git describe --tags --abbrev=0 --match '[0-9]*.[0-9]*.[0-9]*' --exclude '*[^0-9.]*' HEAD); then
  notes_start=(--notes-start-tag "$previous")
fi
# Publish only after every installer, archive and matching feed exists.
gh release create "$TAG" "${assets[@]}" "${feeds[@]}" --repo "$GITHUB_REPOSITORY" \
  --verify-tag --generate-notes "${notes_start[@]}" --notes "$notes" --draft \
  --title "Rabbit IME ${TAG%-rabbit.*} · Release ${TAG##*-rabbit.}"
gh release edit "$TAG" --repo "$GITHUB_REPOSITORY" --draft=false --latest
