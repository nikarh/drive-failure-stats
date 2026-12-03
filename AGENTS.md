When adding dependencies don't edit manifests by hand - use the package manager (`cargo add`) so the latest
versions are used.
Commit your changes. Use conventional commits. Split logical changes into individual commits.
Before committing run `mise run check` (formatting, clippy, tests, cargo-deny).

Commit messages, code, tests and docs describe changes in general terms. Test fixtures are anonymized
(`TEST0001`-style serials, made-up model numbers where the vendor doesn't matter).

## Layout

- `src/archives.rs` - Backblaze's archive names and URLs.
- `src/fetch.rs` - the cache: downloading, verifying (SHA-1 from the server, else every CRC-32), the
  `.verified` records.
- `src/day.rs` - reading one day's CSV into decoded rows.
- `src/measures.rs` - the generic measures: which attribute, how it is decoded, its ranges; and the decoding each
  model's attribute buckets use (`attribute_decoding`). Both are a contract with Spindle: a change to them changes
  the README's tables and bumps `output::FORMAT` if the JSON's meaning changes.
- `src/model.rs` - model keys (what Spindle matches smartctl's model name on), SSD or not, Seagate or not.
- `src/stats.rs` - adding up days per model and pooled, the per-drive state (ranges seen, history for
  `before_failure`, implausible hours).
- `src/output.rs` - the JSON and the spread report.
- `scripts/release.sh` - building and publishing a data release.

## Rules

- Be gentle with Backblaze's servers: never download an archive that is cached and verified, never download in
  parallel, and never build the data in CI.
- When changing a decoding, build with `--report` and look at the spreads: a mistake shows as healthy drives with
  thousands of errors, or ages in the millions of hours.
- The data's attribution is part of every release: `source` in the JSON, `NOTICE.md`, and the release notes.
  Keep Backblaze's conditions intact when changing any of them.
