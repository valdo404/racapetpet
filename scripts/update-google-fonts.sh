#!/usr/bin/env bash
# Refreshes the Google Fonts family catalog the draw.io writer resolves web fonts against.
set -euo pipefail
out="$(dirname "$0")/../crates/racapetpet-drawio/data/google-fonts.txt"
curl -fsSL https://fonts.google.com/metadata/fonts \
  | sed '1s/^[^{]*//' \
  | jq -r '.familyMetadataList[].family' \
  | LC_ALL=C sort -u > "$out"
echo "$(wc -l < "$out") families -> $out"
