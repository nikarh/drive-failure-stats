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
cp NOTICE.md out/NOTICE.md
# Checksums (SHA-512), signed with the project's ML-DSA-87 release key (FIPS 204). The key is kept outside the
# repository, encrypted with a passphrase from the desktop's secret store.
key=${DRIVE_FAILURE_STATS_KEY:-${XDG_DATA_HOME:-$HOME/.local/share}/drive-failure-stats/release-ml-dsa-87.key.pem}
(cd out && sha512sum drive-failure-stats.json report.md NOTICE.md > SHA512SUMS)
secret-tool lookup service drive-failure-stats-release-mldsa \
  | openssl pkeyutl -sign -passin fd:0 -inkey "${key}" -rawin -in out/SHA512SUMS -out out/SHA512SUMS.sig
openssl pkeyutl -verify -pubin -inkey docs/signing-key.pem -rawin -in out/SHA512SUMS -sigfile out/SHA512SUMS.sig

{
  echo "Backblaze Drive Stats from $(jq -r .source.first_day "${json}") to ${last_day}, aggregated by"
  echo "drive-failure-stats $(target/release/drive-failure-stats --version | awk '{print $2}') ($(git rev-parse --short HEAD))."
  echo
  jq -r '"- \(.source.days) days, \(.pooled.hdd.drive_days + .pooled.ssd.drive_days) drive days, \(.pooled.hdd.failures + .pooled.ssd.failures) failures"' "${json}"
  jq -r '"- \(.models | length) models with enough drive days"' "${json}"
  jq -r '"- Archives: \([.source.archives[].name] | join(", "))"' "${json}"
  echo
  echo "\`report.md\` shows how each measure is spread per model, to check the decoding. \`SHA512SUMS\` is signed"
  echo "with the project's ML-DSA-87 release key (docs/signing-key.pem); see the README to verify a download."
  echo
  echo "Data source: Backblaze Drive Stats (https://www.backblaze.com/cloud-storage/resources/hard-drive-test-data)."
  echo "Backblaze's conditions apply to these files: cite Backblaze as the source if you use the data; you are solely"
  echo "responsible for how you use it; the data itself may not be sold. See NOTICE.md. This project is not affiliated"
  echo "with or endorsed by Backblaze."
} > out/notes.md

gh release create "${tag}" "${draft[@]}" --target "$(git rev-parse HEAD)" \
  --title "Drive stats to ${last_day}" --notes-file out/notes.md \
  "${json}" out/report.md out/NOTICE.md out/SHA512SUMS out/SHA512SUMS.sig
echo "released ${tag}"
