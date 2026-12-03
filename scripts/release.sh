#!/usr/bin/env bash
# Builds the JSON from every published quarter and publishes it as a GitHub release, tagged after the last quarter in
# it (data-2026-q3). Run it from a clean checkout of main, pushed; it downloads only what isn't in the cache yet.
#
#   scripts/release.sh [--draft] [--rebuild]
#
# A build in out/ made from this commit and the same cached archives is reused, and so are its signatures when they
# verify, so running it again after a failed publish only publishes. --rebuild builds and signs anew regardless.
set -euo pipefail
cd "$(dirname "$0")/.."
draft=()
rebuild=0
for arg in "$@"; do
  case "${arg}" in
    --draft) draft=(--draft) ;;
    --rebuild) rebuild=1 ;;
    *) echo "unknown argument: ${arg}" >&2; exit 2 ;;
  esac
done

[[ -z "$(git status --porcelain)" ]] || { echo "the checkout has changes: commit them first" >&2; exit 1; }
git fetch -q origin main
[[ "$(git rev-parse HEAD)" == "$(git rev-parse origin/main)" ]] || { echo "HEAD isn't origin/main" >&2; exit 1; }
# Everything needed to publish is checked before the long build.
gh auth status >/dev/null || { echo "gh can't reach GitHub" >&2; exit 1; }

cargo build --locked --release
bin=target/release/drive-failure-stats
"${bin}" fetch
# The release is named after the newest quarter in the cache; one that is out already needs no build.
newest=$(ls cache | sed -n 's/^data_Q\([1-4]\)_\([0-9]\{4\}\)\.zip\.verified$/\2 \1/p' | sort -n | tail -1)
tag="data-${newest% *}-q${newest#* }"
if gh release view "${tag}" >/dev/null 2>&1; then
  echo "${tag} is released already: nothing newer from Backblaze" >&2
  exit 1
fi
json=out/drive-failure-stats.json
key=${DRIVE_FAILURE_STATS_KEY:-${XDG_DATA_HOME:-$HOME/.local/share}/drive-failure-stats/release-ml-dsa-87.key.pem}
gpg_key=D148923F974FD343564F8B04785AAE915321A4F0

# What a build depends on: this commit and the archives in the cache.
stamp="$(git rev-parse HEAD) $(cat cache/*.verified | sha256sum | cut -d' ' -f1)"
if (( rebuild )) || [[ ! -f out/built-from || "$(cat out/built-from)" != "${stamp}" ]]; then
  rm -rf out && mkdir -p out
  "${bin}" build --out "${json}" --report out/report.md
  cp NOTICE.md out/NOTICE.md
  echo "${stamp}" > out/built-from
else
  echo "out/ is built from this commit and these archives already: reusing it" >&2
fi

signed() {
  (cd out && sha512sum --quiet --check SHA512SUMS) \
    && openssl pkeyutl -verify -pubin -inkey docs/signing-key.pem -rawin -in out/SHA512SUMS -sigfile out/SHA512SUMS.sig \
    && gpg --verify out/SHA512SUMS.asc out/SHA512SUMS
}
# Checksums (SHA-512), signed twice: with the project's ML-DSA-87 key (FIPS 204, post-quantum), kept outside the
# repository and encrypted with a passphrase from the desktop's secret store, and with its ed25519 GPG key, for tools
# without ML-DSA. A verifier that checks both is safe as long as either algorithm holds.
if ! signed >/dev/null 2>&1; then
  (cd out && sha512sum drive-failure-stats.json report.md NOTICE.md > SHA512SUMS)
  secret-tool lookup service drive-failure-stats-release-mldsa \
    | openssl pkeyutl -sign -passin fd:0 -inkey "${key}" -rawin -in out/SHA512SUMS -out out/SHA512SUMS.sig
  secret-tool lookup service drive-failure-stats-release-gpg \
    | gpg --batch --yes --pinentry-mode loopback --passphrase-fd 0 --local-user "${gpg_key}" \
      --armor --detach-sign -o out/SHA512SUMS.asc out/SHA512SUMS
fi
signed

last_day=$(jq -r .source.last_day "${json}")
[[ "${tag}" == "data-${last_day%%-*}-q$(( (10#$(echo "${last_day}" | cut -d- -f2) - 1) / 3 + 1 ))" ]] \
  || { echo "the JSON ends on ${last_day}, which isn't in ${tag}" >&2; exit 1; }
{
  echo "Backblaze Drive Stats from $(jq -r .source.first_day "${json}") to ${last_day}, aggregated by"
  echo "drive-failure-stats $("${bin}" --version | awk '{print $2}') ($(git rev-parse --short HEAD))."
  echo
  jq -r '"- \(.source.days) days, \(.pooled.hdd.drive_days + .pooled.ssd.drive_days) drive days, \(.pooled.hdd.failures + .pooled.ssd.failures) failures"' "${json}"
  jq -r '"- \(.models | length) models with enough drive days"' "${json}"
  jq -r '"- Archives: \([.source.archives[].name] | join(", "))"' "${json}"
  echo
  echo "\`report.md\` shows how each measure is spread per model, to check the decoding. \`SHA512SUMS\` is signed"
  echo "twice: SHA512SUMS.sig with the project's ML-DSA-87 key (docs/signing-key.pem) and SHA512SUMS.asc with its"
  echo "GPG key D148923F974FD343564F8B04785AAE915321A4F0 (docs/signing-key.asc). The README says how to verify them."
  echo
  echo "Data source: Backblaze Drive Stats (https://www.backblaze.com/cloud-storage/resources/hard-drive-test-data)."
  echo "Backblaze's conditions apply to these files: cite Backblaze as the source if you use the data; you are solely"
  echo "responsible for how you use it; the data itself may not be sold. See NOTICE.md. This project is not affiliated"
  echo "with or endorsed by Backblaze."
} > out/notes.md

gh release create "${tag}" "${draft[@]}" --target "$(git rev-parse HEAD)" \
  --title "Drive stats to ${last_day}" --notes-file out/notes.md \
  "${json}" out/report.md out/NOTICE.md out/SHA512SUMS out/SHA512SUMS.sig out/SHA512SUMS.asc
echo "released ${tag}"
