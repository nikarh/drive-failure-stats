#!/usr/bin/env bash
# Builds the JSON from every published quarter and publishes it as a GitHub release, tagged after the last quarter in
# it (data-2026-q3). Run it from a clean checkout of main, pushed; it downloads only what isn't in the cache yet.
#
#   scripts/release.sh [--draft]
set -euo pipefail
cd "$(dirname "$0")/.."
draft=()
[[ "${1:-}" == "--draft" ]] && draft=(--draft)

[[ -z "$(git status --porcelain)" ]] || { echo "the checkout has changes: commit them first" >&2; exit 1; }
git fetch -q origin main
[[ "$(git rev-parse HEAD)" == "$(git rev-parse origin/main)" ]] || { echo "HEAD isn't origin/main" >&2; exit 1; }

cargo build --locked --release
rm -rf out && mkdir -p out
json=out/drive-failure-stats.json
target/release/drive-failure-stats --out "${json}" --report out/report.md

last_day=$(jq -r .source.last_day "${json}")
year=${last_day%%-*}
month=$(echo "${last_day}" | cut -d- -f2)
quarter=$(( (10#${month} - 1) / 3 + 1 ))
tag="data-${year}-q${quarter}"
if gh release view "${tag}" >/dev/null 2>&1; then
  echo "${tag} is released already: nothing newer from Backblaze" >&2
  exit 1
fi
(cd out && sha256sum drive-failure-stats.json > drive-failure-stats.json.sha256)

{
  echo "Backblaze Drive Stats from $(jq -r .source.first_day "${json}") to ${last_day}, aggregated by"
  echo "drive-failure-stats $(target/release/drive-failure-stats --version | awk '{print $2}') ($(git rev-parse --short HEAD))."
  echo
  jq -r '"- \(.source.days) days, \(.pooled.hdd.drive_days + .pooled.ssd.drive_days) drive days, \(.pooled.hdd.failures + .pooled.ssd.failures) failures"' "${json}"
  jq -r '"- \(.models | length) models with enough drive days"' "${json}"
  jq -r '"- Archives: \([.source.archives[].name] | join(", "))"' "${json}"
  echo
  echo "\`report.md\` shows how each measure is spread per model, to check the decoding."
  echo
  echo "Source: Backblaze Drive Stats (https://www.backblaze.com/cloud-storage/resources/hard-drive-test-data)."
  echo "The data is Backblaze's, free to use when Backblaze is cited as the source; it may not be sold."
} > out/notes.md

gh release create "${tag}" "${draft[@]}" --target "$(git rev-parse HEAD)" \
  --title "Drive stats to ${last_day}" --notes-file out/notes.md \
  "${json}" out/drive-failure-stats.json.sha256 out/report.md
echo "released ${tag}"
