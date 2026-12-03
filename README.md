# drive-failure-stats

[Backblaze](https://www.backblaze.com/cloud-storage/resources/hard-drive-test-data) publishes a CSV a day of every
drive in its data centres since 2013: model, serial number, SMART values, and whether the drive failed that day.
drive-failure-stats downloads those archives once into a cache and adds them up into one small JSON file:

- **per drive model:** drive days and failures, so the annualized failure rate;
- **per range of generic SMART measures** (pending sectors, reallocated sectors, command timeouts, age,
  temperature, ...): how many drive days were spent there and how many drives failed there, per model and across
  all models;
- **per year of service:** drives of one model bought in different years are different batches, and can fail at
  different rates;
- **per attribute of each model:** every SMART attribute the model reports, rare and vendor-specific ones
  included (ECC operations, helium, load friction, ...), by raw value (decoded where the measures decode it) and by
  the vendor's normalized value;
- **before a failure:** what the failed drives showed (media errors, interface errors, mechanical trouble, or
  nothing).

The JSON is meant for [Spindle](https://github.com/nikarh/spindle), which shows the numbers for each disk next
to its own values. It is released here as a GitHub release, once a quarter.

## Usage

```sh
drive-failure-stats                 # download what's missing, then build drive-failure-stats.json
drive-failure-stats fetch           # only download
drive-failure-stats build           # only build, from the cache (no network)
```

| Option | Default | |
|---|---|---|
| `--cache <dir>` | `cache` | The archives, in the current directory (the project's `cache/`, ignored by git). |
| `--out <file>` | `drive-failure-stats.json` | The JSON. |
| `--report <file>` | none | A Markdown report of each measure's spread per model, for checking the decoding. |
| `--archives <names>` | all published | Only these, e.g. `data_2015,data_Q3_2026`. |
| `--recheck` | off | Ask the server whether cached archives changed, and download changed ones again. |
| `--verify` | off | Hash cached archives again and compare with what was verified. |
| `--jobs <n>` | cores, at most 8 | Days read at once (about 80 MB of memory each). |
| `--min-drive-days <n>` | `1000` | Models with fewer drive days (about 3 drive-years) are left out of `models`. |
| `--pretty` | off | Indented JSON. |

### What it downloads, and when

The archives are a zip a year for 2013-2015, then one a quarter, at
`https://f001.backblazeb2.com/file/Backblaze-Hard-Drive-Data/`. All of them up to Q3 2026 are 37 GB (272 GB of
CSV inside); a quarter adds 1.3-2.1 GB. The CSVs are read straight from the zips, never unpacked.

- An archive is downloaded only if the cache doesn't have it. Downloads run one at a time and resume where they
  stopped.
- After a download, the archive is checked against the SHA-1 Backblaze's storage reports for it. When it reports
  none, every file in the zip is read and its CRC-32 checked. The result is recorded next to the archive
  (`<name>.zip.verified`).
- A cached archive with a matching record (same size and modification time) is used without contacting
  Backblaze. The only requests on a run with everything cached are for the quarters not published yet (one `HEAD`
  each).
- `--recheck` asks about every cached archive (one `HEAD` each) and downloads one again only if Backblaze
  replaced it. `--verify` hashes the cache again, without the network.

Building from the full cache takes several minutes on 8 cores.

## The JSON

An excerpt of a build of two archives (2013 and Q3 2026):

```json
{
  "format": 2,
  "source": {
    "name": "Backblaze Drive Stats",
    "url": "https://www.backblaze.com/cloud-storage/resources/hard-drive-test-data",
    "attribution": "Data source: Backblaze Drive Stats (…). Aggregated by drive-failure-stats, which is not …",
    "terms": "This file is derived from Backblaze's Drive Stats data and Backblaze's conditions for it apply: …",
    "first_day": "2013-04-10", "last_day": "2026-09-30", "days": 358,
    "archives": [{ "name": "data_2013", "size": 80983520, "sha1": "acdc6720…" }]
  },
  "measures": {
    "pending_sectors": { "attributes": [197], "group": "media", "unit": "sectors", "bounds": [0, 1, 8, 64, 512] }
  },
  "decodings": {
    "celsius": { "description": "the low byte, °C (…); outside 1-99 has no value", "buckets": "linear" },
    "low32": { "description": "the low 32 bits", "buckets": "log2" }
  },
  "pooled": { "hdd": { "…": "the same as a model" }, "ssd": { "…": "…" } },
  "models": {
    "WUH722222ALE6L4": {
      "names": ["WDC WUH722222ALE6L4"],
      "ssd": false,
      "capacity_bytes": 22000969973760,
      "drives": 50432, "drive_days": 4452162, "failures": 33,
      "first_day": "2026-07-01", "last_day": "2026-09-30",
      "measures": {
        "pending_sectors": [[4437116, 6, 50314], [0, 0, 0], [11272, 3, 241], [3037, 7, 96], [737, 17, 38]]
      },
      "before_failure": {
        "failures": 33, "no_smart": 0,
        "present": { "media": 28, "interface": 0, "mechanical": 3, "none": 5 },
        "with_history": 25,
        "rose": { "media": 21, "interface": 0, "mechanical": 2, "none": 4 }
      },
      "cohorts": {
        "2023": [2370, 217381, 4], "2024": [27434, 2516814, 14], "2025": [14484, 1331524, 11], "2026": [6144, 386443, 4]
      },
      "attributes": {
        "5": {
          "decoding": "low32",
          "raw": [[0, 4430299, 23], [1, 7373, 3], [2, 4811, 0], [3, 3646, 2], [4, 2118, 0], [5, 1536, 1], "…"],
          "normalized": [[0, 29, 1], [9, 124, 3], [10, 4451987, 29], "…"]
        },
        "22": { "decoding": "percent", "raw": [[100, 4452162, 33]], "normalized": [[10, 4452162, 33]] },
        "194": { "decoding": "celsius", "raw": [[21, 1408, 0], [22, 9921, 0], [23, 31784, 1], "…"], "normalized": ["…"] }
      }
    }
  }
}
```

- **`models`** are keyed by model number (below). `names` are how Backblaze wrote it.
- **`measures`**, per measure, has one entry per range (`bounds` are each range's lower bound, in the measure's
  unit): `[drive days, failures, drives]`. Drive days are days a drive spent in the range; failures are drives
  that failed while in it; drives are the drives that were in it at least once. The annualized failure rate of a
  range is `failures / drive days × 365`. A measure a model never reported is left out.
- **`pooled`**: the same for all hard disks (`hdd`) and all SSDs (`ssd`), every model included. It's the answer
  for a model Backblaze doesn't run.
- **`before_failure`**, of the drives that failed:
  - `no_smart`: had no media, interface or mechanical values at all on their last day;
  - `present`: had a value above zero in the group on their last day (`none`: in no group);
  - `rose`: of the `with_history` ones (values from at least 30 days before are known), had a value rise since
    then.
- **`cohorts`**: by the year the drives went into service, `[drives, drive days, failures]`. The year is the day a
  drive is first seen less its power-on hours, so it also places drives that were already running when the data
  starts. `unknown`: no power-on hours when first seen. Backblaze's data has no manufacturing date, so the year of
  service stands in for the batch: drives bought together are usually made together.
- **`attributes`**: every attribute the model reported, by number. `decoding` names how its raw values were
  decoded before they were counted (see below); `raw` counts the decoded values in the decoding's buckets;
  `normalized` counts the vendor's own 1-253 scale in tens (bucket k is 10k to 10k + 9). Each is
  `[bucket, drive days, failures]`, empty buckets left out. A raw value that decodes to nothing (a temperature of
  0, hours above 25 years, …) isn't counted in `raw`, so `raw` can have fewer drive days than `normalized`. These
  are per model only: the same attribute means different things for different vendors. The measures above are the
  comparable subset.
- **`decodings`**: each decoding a model's attribute can name, with what it does and its `buckets`: `log2` (bucket 0
  is 0, bucket k is 2^(k-1) to 2^k - 1) or `linear` (bucket k is the value k).
- Counts are raw: the reader decides how few drive days are too few to say anything.

### Model keys

A model is matched on its model number: upper case, `_` read as a space, without a leading vendor word (`WDC`,
`WD`, `HGST`, `HITACHI`, `TOSHIBA`, `SEAGATE`, `SAMSUNG`, `MICRON`, `CRUCIAL`, `INTEL`), and without a `-xxxx`
suffix on the last word. So smartctl's `ST12000NM0008-2H3101` and Backblaze's `ST12000NM0008` are both
`ST12000NM0008`, and `WDC WUH722222ALE6L4` is `WUH722222ALE6L4`.

### Attribute decodings

Several attributes pack more than one number into their raw value: most drives keep the lowest and highest
temperature ever seen above the current one (28 °C, lowest 20, highest 45 is `0x002D0014001C`, 193 billion), and
Seagate counts operations below its read and seek errors. Bucketed as they are, such values group drives by
something else than the attribute's number. So a model's attribute is decoded the way the measures decode it for
that kind of drive (Seagate hard disk, SSD, other), and left as it is where there is no rule:

| Attribute | Seagate hard disks (`ST` + digit) | Other hard disks | SSDs | Buckets |
|---|---|---|---|---|
| 1, 7 | `seagate_errors`: bits 32-47 | `low16` | `low16` | log2 |
| 10 | `low16` | `low16` | `low16` | log2 |
| 188 | `timeouts` | `timeouts` | `timeouts` | log2 |
| 4, 5, 12, 184, 187, 189, 192, 193, 196, 197, 198, 199 | `low32` | `low32` | `low32` | log2 |
| 9 | `hours` | `hours` | `hours` | log2 |
| 240 | `hours` | `raw` | `raw` | log2 |
| 194, 190 | `celsius`: the low byte | `celsius` | `celsius` | linear |
| 22 | `percent` | `percent` | `percent` | linear |
| 241, 242 | `terabytes` | `terabytes` | `raw` | log2 |
| any other | `raw` | `raw` | `raw` | log2 |

The decodings are those of the measures' table below, with no value where a measure has none: `low32`, `low16`,
`seagate_errors` (bits 32-47), `timeouts` (as `command_timeouts`), `hours` (low 32 bits, none above 25 years),
`celsius` (the low byte, none outside 1-99), `percent` (low 16 bits, none above 100), `terabytes` (as
`written_tb`), `raw` (the value as it is). 190, the airflow temperature, is packed like 194. 9 and 240 are each
decoded by themselves: the measure `power_on_hours` combines them (and leaves out a drive's implausible hours), the
attributes don't.

Temperatures and percentages are bucketed by value, a bucket per °C or per cent: a few degrees matter, and in
powers of two everything between 32 and 63 °C would be one bucket. A reader adds up neighbouring buckets for
whatever ranges it shows. Everything else spans orders of magnitude and stays in powers of two.

To find a disk's bucket: take the model's attribute's `decoding`, apply it to the disk's raw value, and bucket the
result by the decoding's `buckets` in `decodings`. A value that decodes to nothing has no bucket.

### Measures

Each measure is an ATA attribute's raw value, decoded so it means the same for every vendor. A reader must decode
its own drive's values the same way before looking them up.

| Measure | Attribute | Group | Decoding |
|---|---|---|---|
| `reallocated_sectors` | 5 | media | low 32 bits |
| `reallocation_events` | 196 | media | low 32 bits |
| `pending_sectors` | 197 | media | low 32 bits |
| `uncorrectable_sectors` | 198 | media | low 32 bits |
| `reported_uncorrectable` | 187 | media | low 32 bits |
| `end_to_end_errors` | 184 | media | low 32 bits |
| `read_errors` | 1 | media | Seagate hard disks (`ST` + digit): bits 32-47 (the low 32 bits count operations). Others: low 16 bits (WD and HGST pack other fields above). |
| `seek_errors` | 7 | mechanical | as `read_errors` |
| `spin_retries` | 10 | mechanical | low 16 bits |
| `high_fly_writes` | 189 | mechanical | low 32 bits |
| `helium_percent` | 22 | mechanical | low 16 bits, a percentage (WD and HGST repeat it above); above 100 is left out |
| `command_timeouts` | 188 | interface | a value above 16 bits with nothing above bit 47 is three 16-bit counters (Seagate, WD): the low 16 bits. Else low 32 bits. |
| `crc_errors` | 199 | interface | low 32 bits |
| `power_on_hours` | 9, 240 | usage | low 32 bits; above 25 years is another unit and left out. Seagate hard disks: the larger of 9 and 240 (head-flying hours), since 9 restarts from zero on some firmware after about 78,000 hours. |
| `temperature` | 194 | usage | the low byte, °C (higher bytes hold the lowest and highest seen); outside 1-99 is left out |
| `load_cycles` | 193 | usage | low 32 bits |
| `start_stops` | 4 | usage | low 32 bits |
| `power_cycles` | 12 | usage | low 32 bits |
| `power_off_retracts` | 192 | usage | low 32 bits |
| `written_tb` | 241 | usage | 512-byte sectors in the low 48 bits, in whole TB. Hard disks only: SSDs count in units of their own. |
| `read_tb` | 242 | usage | as `written_tb` |
| `workload_tb_per_year` | 241, 242, 9 | usage | (`written_tb` + `read_tb`) / years of `power_on_hours`, from half a year on |

Ranges: the error counts are `0`, `1-7`, `8-63`, `64-511` and `512+`. Power-on hours are in years (0-1, 1-2, …,
8-10, 10+). The other measures have ranges of their own (see `bounds`).

Attributes that mean something different per vendor, or that only one vendor reports, aren't in this table but are
in each model's `attributes`: for example Seagate's ECC operations (195, which counts operations, not errors),
Toshiba's load friction and disk shift (224, 220), spin-up time (3, in each vendor's units), and SSD wear
indicators.

A drive's power-on hours are left out from the first day they are fewer than the time the drive has been in the
data (some firmware reports hours since a reset, or in another unit).

### What the numbers are and aren't

- **A failure is Backblaze's**: the `failure` column is 1 on a drive's last day in service when it was removed for
  failing. That includes drives that stopped working and drives Backblaze replaced because their SMART values or
  its storage system's errors crossed its limits. No cause is recorded. So high counts of reallocated or pending
  sectors partly predict failure because Backblaze acts on them.
- **The fleet** is mostly large enterprise hard disks spinning all the time in data centres. Desktop and NAS
  models are few; SSDs are boot drives; there are no NVMe drives.
- Rows of a drive after the day it failed are ignored.

## Releases

Each release is the data up to a quarter, tagged `data-<year>-q<quarter>`:

| Asset | Contents |
| --- | --- |
| `drive-failure-stats.json` | The data |
| `report.md` | Each measure's spread per model, for checking the decoding |
| `NOTICE.md` | Where the data comes from and Backblaze's conditions for it |
| `SHA512SUMS` | SHA-512 checksums of the above |
| `SHA512SUMS.sig` | Their ML-DSA-87 signature |
| `SHA512SUMS.asc` | Their ed25519 GPG signature |

The newest is always at
`https://github.com/nikarh/drive-failure-stats/releases/latest/download/drive-failure-stats.json`.

### Verifying a download

`SHA512SUMS` is signed twice, with two keys:

- `SHA512SUMS.sig`: **ML-DSA-87** (FIPS 204), the post-quantum signature of NSA's CNSA 2.0 suite. Checking it takes
  OpenSSL 3.5 or later (`openssl version`).
- `SHA512SUMS.asc`: **ed25519** with GnuPG, which any GPG checks.

Check both where you can: then a forged release needs both algorithms broken. Where OpenSSL is older, the GPG
signature alone still works.

```sh
base=https://github.com/nikarh/drive-failure-stats/releases/latest/download
keys=https://raw.githubusercontent.com/nikarh/drive-failure-stats/main/docs
curl -fsSLO "$base/drive-failure-stats.json" -O "$base/SHA512SUMS" -O "$base/SHA512SUMS.sig" -O "$base/SHA512SUMS.asc"

curl -fsSLO "$keys/signing-key.pem"
openssl pkeyutl -verify -pubin -inkey signing-key.pem -rawin -in SHA512SUMS -sigfile SHA512SUMS.sig

curl -fsSL "$keys/signing-key.asc" | gpg --import
gpg --verify SHA512SUMS.asc SHA512SUMS

sha512sum --check --ignore-missing SHA512SUMS
```

The keys:

- ML-DSA-87, `docs/signing-key.pem`. Its fingerprint, the SHA-384 of its DER encoding
  (`openssl pkey -pubin -in signing-key.pem -outform DER | sha384sum`), is
  `81c01de19590cb222deed220b88ed9c01c02b52628a80ab49517a0bbaf83e2bee7c59251908d3dab258cabff72852d41`.
- ed25519, `docs/signing-key.asc`: "drive-failure-stats releases", `D148923F974FD343564F8B04785AAE915321A4F0`,
  expires 2029-12-02.

### Making one, each quarter

Backblaze publishes a quarter's archive a month or two after the quarter ends. The **New Backblaze data** workflow
checks every Monday (one `HEAD` request per quarter, nothing downloaded) and opens an issue when a quarter newer
than the last release is out.

Then, on a clean, pushed `main` of a checkout whose `cache/` holds the earlier archives:

```sh
mise run release
```

`scripts/release.sh` downloads only the new archive and stops there when its quarter is released already. Then it
builds the JSON and the report, signs the checksums with both release keys (the ML-DSA key in
`~/.local/share/drive-failure-stats/release-ml-dsa-87.key.pem`, or `$DRIVE_FAILURE_STATS_KEY`, the GPG key in your
keyring; both passphrases from the desktop's secret store) and creates the release with `gh`. When publishing fails,
run it again: it reuses the build and the signatures in `out/` when they come from the same commit and archives
(`--rebuild` builds anew). Close the issue afterwards.

The data is never built in CI: that would download all 37 GB from Backblaze on every run.

## Development

[mise](https://mise.jdx.dev) installs the tools and runs the tasks:

- `mise run check`: formatting, clippy, tests, cargo-deny.
- `mise run data`: the JSON and the report in `out/`, from the cache (downloading what's missing).
- `mise run release`: see above.

## License and attribution

The code is licensed under MIT OR Apache-2.0, at your option. That covers the code only.

The data in the releases is derived from [Backblaze Drive Stats](https://www.backblaze.com/cloud-storage/resources/hard-drive-test-data),
and Backblaze's conditions for that data apply to it
([how you can use the data](https://www.backblaze.com/cloud-storage/resources/hard-drive-test-data#howYouCanUseTheData)):

1. cite Backblaze as the source if you use the data;
2. you are solely responsible for how you use the data;
3. you may sell derivative works based on the data, but not the data itself.

Each release carries `NOTICE.md` with these conditions, and the JSON names its source and terms in `source`. Anything
that shows numbers from it should credit Backblaze Drive Stats as their source. This project is not affiliated with
or endorsed by Backblaze.
