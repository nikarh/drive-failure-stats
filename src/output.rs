//! The JSON, and a Markdown report of each measure's spread for checking the decoding.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::Serialize;

use crate::dates;
use crate::day::RAW_BUCKETS;
use crate::measures::{self, Buckets, Decoding, Group, NONE};
use crate::stats::{Aggregate, Before, ModelInfo, SIGNS, Stats, UNKNOWN_YEAR};

/// The version of the JSON's shape.
pub const FORMAT: u32 = 2;

pub const SOURCE_URL: &str =
    "https://www.backblaze.com/cloud-storage/resources/hard-drive-test-data";

pub const ATTRIBUTION: &str = "Data source: Backblaze Drive Stats \
    (https://www.backblaze.com/cloud-storage/resources/hard-drive-test-data). Aggregated by drive-failure-stats, \
    which is not affiliated with or endorsed by Backblaze.";

pub const TERMS: &str = "This file is derived from Backblaze's Drive Stats data and Backblaze's conditions for it \
    apply: cite Backblaze as the source if you use the data; you are solely responsible for how you use it; the \
    data itself may not be sold (derivative works may be). See \
    https://www.backblaze.com/cloud-storage/resources/hard-drive-test-data#howYouCanUseTheData";

#[derive(Serialize)]
pub struct Output {
    pub format: u32,
    pub source: Source,
    pub measures: BTreeMap<&'static str, MeasureInfo>,
    /// How attributes' raw values are decoded before they are bucketed, by the name each model's attribute gives.
    pub decodings: BTreeMap<Decoding, DecodingInfo>,
    /// `hdd` and `ssd`: every model of the kind.
    pub pooled: BTreeMap<&'static str, StatsOut>,
    /// By model key (see the README).
    pub models: BTreeMap<String, ModelOut>,
}

#[derive(Serialize)]
pub struct Source {
    pub name: &'static str,
    pub url: &'static str,
    pub attribution: &'static str,
    pub terms: &'static str,
    pub first_day: String,
    pub last_day: String,
    pub days: usize,
    pub archives: Vec<ArchiveOut>,
}

#[derive(Serialize)]
pub struct ArchiveOut {
    pub name: String,
    pub size: u64,
    pub sha1: String,
}

#[derive(Serialize)]
pub struct MeasureInfo {
    /// The ATA attributes it is decoded from.
    pub attributes: &'static [u8],
    pub group: Group,
    pub unit: &'static str,
    /// The lower bound of each range.
    pub bounds: &'static [u32],
}

#[derive(Serialize)]
pub struct DecodingInfo {
    pub description: &'static str,
    pub buckets: Buckets,
}

#[derive(Serialize)]
pub struct StatsOut {
    pub drives: u64,
    pub drive_days: u64,
    pub failures: u64,
    pub first_day: String,
    pub last_day: String,
    /// Per measure, per range: [drive days, failures, drives].
    pub measures: BTreeMap<&'static str, Vec<[u64; 3]>>,
    pub before_failure: BeforeOut,
}

#[derive(Serialize)]
pub struct Signs {
    pub media: u64,
    pub interface: u64,
    pub mechanical: u64,
    pub none: u64,
}

#[derive(Serialize)]
pub struct BeforeOut {
    pub failures: u64,
    pub no_smart: u64,
    /// Above zero on the last day.
    pub present: Signs,
    pub with_history: u64,
    /// Risen since at least 30 days before.
    pub rose: Signs,
}

#[derive(Serialize)]
pub struct ModelOut {
    pub names: Vec<String>,
    pub ssd: bool,
    /// The most common capacity.
    pub capacity_bytes: u64,
    #[serde(flatten)]
    pub stats: StatsOut,
    /// By the year the drives went into service (`unknown`: no power-on hours): [drives, drive days, failures].
    pub cohorts: BTreeMap<String, [u64; 3]>,
    /// Every attribute the model reported, by number.
    pub attributes: BTreeMap<u8, AttributeOut>,
}

/// One attribute's drive days and failures by value: `[bucket, drive days, failures]`, empty buckets left out.
#[derive(Serialize)]
pub struct AttributeOut {
    /// How the raw values were decoded before they were bucketed (see [`Output::decodings`]).
    pub decoding: Decoding,
    /// Decoded raw values, in the decoding's buckets. Values that decode to nothing aren't counted.
    pub raw: Vec<[u64; 3]>,
    /// The vendor's normalized value (1-253) in tens: bucket k is 10k to 10k + 9.
    pub normalized: Vec<[u64; 3]>,
}

fn signs(counts: [u64; 3], none: u64) -> Signs {
    debug_assert_eq!(SIGNS, [Group::Media, Group::Interface, Group::Mechanical]);
    let [media, interface, mechanical] = counts;
    Signs {
        media,
        interface,
        mechanical,
        none,
    }
}

fn before(b: &Before) -> BeforeOut {
    BeforeOut {
        failures: b.failures,
        no_smart: b.no_smart,
        present: signs(b.present, b.present_none),
        with_history: b.with_history,
        rose: signs(b.rose, b.rose_none),
    }
}

fn stats(s: &Stats) -> StatsOut {
    let measures = measures::ALL
        .iter()
        .zip(&s.measures)
        .filter(|(_, cells)| cells.iter().any(|c| c.drive_days > 0))
        .map(|(m, cells)| {
            let ranges = cells
                .iter()
                .take(m.bounds.len())
                .map(|c| [c.drive_days, c.failures, c.drives])
                .collect();
            (m.name, ranges)
        })
        .collect();
    let day = |d: i64| {
        if d == i64::MAX || d == i64::MIN {
            String::new()
        } else {
            dates::format(d)
        }
    };
    StatsOut {
        drives: s.drives,
        drive_days: s.drive_days,
        failures: s.failures,
        first_day: day(s.first_day),
        last_day: day(s.last_day),
        measures,
        before_failure: before(&s.before),
    }
}

fn model(info: &ModelInfo) -> ModelOut {
    let capacity_bytes = info
        .capacities
        .iter()
        .filter(|&(&c, _)| c > 0)
        .max_by_key(|&(&c, &n)| (n, c))
        .map_or(0, |(&c, _)| c);
    let buckets = |slots: &[[u64; 2]]| -> Vec<[u64; 3]> {
        (0u64..)
            .zip(slots)
            .filter(|(_, c)| c[0] > 0)
            .map(|(bucket, c)| [bucket, c[0], c[1]])
            .collect()
    };
    ModelOut {
        names: info.names.iter().cloned().collect(),
        ssd: info.ssd,
        capacity_bytes,
        stats: stats(&info.stats),
        cohorts: info
            .cohorts
            .iter()
            .map(|(&year, c)| {
                let key = if year == UNKNOWN_YEAR {
                    "unknown".to_owned()
                } else {
                    year.to_string()
                };
                (key, [c.drives, c.drive_days, c.failures])
            })
            .collect(),
        attributes: info
            .attributes
            .iter()
            .map(|(&attribute, a)| {
                let (raw, normalized) = a.counts.split_at(RAW_BUCKETS.min(a.counts.len()));
                (
                    attribute,
                    AttributeOut {
                        decoding: a.decoding,
                        raw: buckets(raw),
                        normalized: buckets(normalized),
                    },
                )
            })
            .collect(),
    }
}

/// The models with at least `min_drive_days`.
fn kept(agg: &Aggregate, min_drive_days: u64) -> impl Iterator<Item = &ModelInfo> {
    agg.models
        .iter()
        .filter(move |m| m.stats.drive_days >= min_drive_days)
}

#[must_use]
pub fn build(agg: &Aggregate, archives: Vec<ArchiveOut>, min_drive_days: u64) -> Output {
    let [hdd, ssd] = &agg.pooled;
    let first = hdd.first_day.min(ssd.first_day);
    let last = hdd.last_day.max(ssd.last_day);
    Output {
        format: FORMAT,
        source: Source {
            name: "Backblaze Drive Stats",
            url: SOURCE_URL,
            attribution: ATTRIBUTION,
            terms: TERMS,
            first_day: if first == i64::MAX {
                String::new()
            } else {
                dates::format(first)
            },
            last_day: if last == i64::MIN {
                String::new()
            } else {
                dates::format(last)
            },
            days: agg.days(),
            archives,
        },
        measures: measures::ALL
            .iter()
            .map(|m| {
                let info = MeasureInfo {
                    attributes: m.attributes,
                    group: m.group,
                    unit: m.unit,
                    bounds: m.bounds,
                };
                (m.name, info)
            })
            .collect(),
        decodings: Decoding::ALL
            .into_iter()
            .map(|d| {
                let info = DecodingInfo {
                    description: d.description(),
                    buckets: d.buckets(),
                };
                (d, info)
            })
            .collect(),
        pooled: [("hdd", stats(hdd)), ("ssd", stats(ssd))]
            .into_iter()
            .collect(),
        models: kept(agg, min_drive_days)
            .map(|m| (m.key.clone(), model(m)))
            .collect(),
    }
}

/// Quantiles of each measure's last value on drives that didn't fail, per model: a wrongly decoded attribute shows
/// as an odd spread (healthy drives with thousands of "errors", hours in the millions).
#[must_use]
pub fn report(agg: &Aggregate, min_drive_days: u64) -> String {
    let mut values: Vec<Vec<Vec<u32>>> = vec![vec![Vec::new(); measures::N]; agg.models.len()];
    for (model, failed, last) in agg.last_values() {
        if failed {
            continue;
        }
        let Some(per_measure) = values.get_mut(model as usize) else {
            continue;
        };
        for (v, &value) in per_measure.iter_mut().zip(last) {
            if value != NONE {
                v.push(value);
            }
        }
    }
    let mut out = String::from(
        "# Measure spreads\n\nThe last value of each drive that didn't fail. A decoding mistake shows as an odd \
         spread.\n",
    );
    let mut models: Vec<(&ModelInfo, &mut Vec<Vec<u32>>)> = agg
        .models
        .iter()
        .zip(values.iter_mut())
        .filter(|(m, _)| m.stats.drive_days >= min_drive_days)
        .collect();
    models.sort_by(|a, b| a.0.key.cmp(&b.0.key));
    for (info, per_measure) in models {
        let _ = write!(
            out,
            "\n## {}\n\n{} drives, {} drive days, {} failures, {} drive days without plausible power-on hours, names: {}\n\n",
            info.key,
            info.stats.drives,
            info.stats.drive_days,
            info.stats.failures,
            info.implausible_hours,
            info.names.iter().cloned().collect::<Vec<_>>().join(", ")
        );
        let cohorts: Vec<String> = info
            .cohorts
            .iter()
            .filter(|(_, c)| c.drive_days > 0)
            .map(|(&year, c)| {
                let year = if year == UNKNOWN_YEAR {
                    "unknown".to_owned()
                } else {
                    year.to_string()
                };
                #[expect(clippy::cast_precision_loss, reason = "a rate for reading")]
                let afr = c.failures as f64 / c.drive_days as f64 * 365.0 * 100.0;
                format!("{year}: {} drives, {afr:.2}%", c.drives)
            })
            .collect();
        let _ = writeln!(
            out,
            "Annualized failure rate by year in service: {}\n",
            cohorts.join("; ")
        );
        let _ = writeln!(
            out,
            "| measure | drives | p50 | p90 | p99 | max |\n|---|---|---|---|---|---|"
        );
        for (m, v) in measures::ALL.iter().zip(per_measure.iter_mut()) {
            if v.is_empty() {
                continue;
            }
            v.sort_unstable();
            let q = |p: usize| v.get((v.len() - 1) * p / 100).copied().unwrap_or_default();
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} | {} | {} |",
                m.name,
                v.len(),
                q(50),
                q(90),
                q(99),
                q(100)
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::day::{Day, Row};

    #[test]
    fn shape() {
        let mut agg = Aggregate::new();
        let mut values = [NONE; measures::N];
        values[2] = 3;
        let mut counts = vec![[0; 2]; crate::day::ATTRIBUTE_SLOTS];
        counts[28] = [1, 1];
        let day = Day {
            attributes: vec![194],
            counts: vec![counts],
            day: dates::parse("2026-09-30").unwrap(),
            models: vec!["WDC TESTMODEL1".into()],
            kinds: vec![measures::Kind::default()],
            rows: vec![Row {
                serial: "TEST0001".into(),
                model: 0,
                failure: true,
                capacity: 4_000_000,
                values,
            }],
        };
        agg.add(day);
        let out = build(&agg, Vec::new(), 1);
        let json = serde_json::to_value(&out).unwrap();
        let model = &json["models"]["TESTMODEL1"];
        assert_eq!(model["names"][0], "WDC TESTMODEL1");
        assert_eq!(model["capacity_bytes"], 4_000_000);
        assert_eq!(model["failures"], 1);
        assert_eq!(
            model["measures"]["pending_sectors"],
            serde_json::json!([[0, 0, 0], [1, 1, 1], [0, 0, 0], [0, 0, 0], [0, 0, 0]])
        );
        assert_eq!(model["before_failure"]["present"]["media"], 1);
        assert_eq!(json["source"]["last_day"], "2026-09-30");
        assert_eq!(
            json["measures"]["power_on_hours"]["attributes"],
            serde_json::json!([9, 240])
        );
        assert_eq!(model["cohorts"]["unknown"], serde_json::json!([1, 1, 1]));
        assert_eq!(
            model["attributes"]["194"],
            serde_json::json!({ "decoding": "celsius", "raw": [[28, 1, 1]], "normalized": [] })
        );
        assert_eq!(json["format"], 2);
        assert_eq!(json["decodings"]["celsius"]["buckets"], "linear");
        assert_eq!(json["decodings"]["seagate_errors"]["buckets"], "log2");
        assert_eq!(
            json["decodings"].as_object().unwrap().len(),
            Decoding::ALL.len()
        );
        assert_eq!(json["pooled"]["ssd"]["drive_days"], 0);
        assert!(build(&agg, Vec::new(), 2).models.is_empty());
        assert!(report(&agg, 1).contains("## TESTMODEL1"));
    }
}
