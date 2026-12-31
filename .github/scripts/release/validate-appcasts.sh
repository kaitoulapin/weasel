#!/usr/bin/env bash
shopt -s nullglob
tag="$TAG"
for arch in x64 arm64; do
  test -s "artifacts/$arch/weasel-$arch-$ARTIFACT_VERSION-symbols.7z"
done
if [[ "$EXPERIMENTAL" == true ]]; then
  tag=latest
  test -s "artifacts/x64-experimental/weasel-x64-$ARTIFACT_VERSION-independent-vello-gpu-symbols.7z"
elif [[ "$EVENT" == workflow_dispatch ]]; then
  # A synthetic stable tag is used only for signed feed validation.
  tag="$(tr -d '\r\n' < VERSION)-rabbit.999999"
fi
python3 -B update/generate-appcast.py --tag "$tag" \
  --artifact-version "$ARTIFACT_VERSION" --output appcasts \
  artifacts/*/*-installer.exe artifacts/*/*-portable.7z
feeds=(appcasts/appcast-*.xml)
if [[ "$EXPERIMENTAL" == true ]]; then
  [[ ${#feeds[@]} -eq 12 ]]
else
  [[ ${#feeds[@]} -eq 8 ]]
fi
