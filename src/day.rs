//! One day's CSV: a row per drive in service that day.

use std::collections::HashMap;
use std::io::Read;

use crate::measures::{self, Decoding, Kind, NONE};
use crate::model;

/// Raw values are counted after their attribute's decoding ([`measures::attribute_decoding`]), in the decoding's
/// buckets: powers of two (bucket 0 is 0, bucket k is 2^(k-1) to 2^k - 1, at most 64) or the value itself (at most
/// [`measures::LINEAR_MAX`]).
pub const RAW_BUCKETS: usize = 101;
/// Normalized values (the vendor's own 1-253 scale) in tens: bucket k is 10k to 10k + 9.
pub const NORMALIZED_BUCKETS: usize = 26;
/// Counts of one attribute: the raw buckets, then the normalized ones.
pub const ATTRIBUTE_SLOTS: usize = RAW_BUCKETS + NORMALIZED_BUCKETS;

/// [drive days, failures].
pub type Count = [u32; 2];

/// A drive on one day.
pub struct Row {
    pub serial: Box<str>,
    /// An index into [`Day::models`].
    pub model: u32,
    pub failure: bool,
    pub capacity: u64,
    /// Each measure's decoded value, or [`NONE`].
    pub values: [u32; measures::N],
}

pub struct Day {
    pub day: i64,
    /// The model names of the day (cleaned), indexed by [`Row::model`].
    pub models: Vec<String>,
    pub rows: Vec<Row>,
    /// Each model's kind, indexed by [`Row::model`].
    pub kinds: Vec<Kind>,
    /// The attributes the day's CSV has columns for.
    pub attributes: Vec<u8>,
    /// Per model, per attribute of [`Day::attributes`]: [`ATTRIBUTE_SLOTS`] counts.
    pub counts: Vec<Vec<Count>>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Csv(#[from] csv::Error),
    #[error("no {0} column")]
    Column(&'static str),
}

/// A number as the data writes it: an integer, sometimes `123.0`, empty when unknown.
fn number(field: &[u8]) -> Option<u64> {
    let s = std::str::from_utf8(field).ok()?.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(n) = s.parse::<u64>() {
        return Some(n);
    }
    let f: f64 = s.parse().ok()?;
    // Integral and in range: the conversion is exact.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    (f.is_finite() && f >= 0.0 && f.fract() == 0.0 && f < 1.8e19).then_some(f as u64)
}

/// The normalized bucket of a value.
#[must_use]
pub fn normalized_bucket(value: u64) -> usize {
    usize::try_from(value / 10).map_or(NORMALIZED_BUCKETS - 1, |b| b.min(NORMALIZED_BUCKETS - 1))
}

struct Columns {
    serial: usize,
    model: usize,
    failure: usize,
    capacity: Option<usize>,
    /// Per measure, its first attribute's raw column.
    measures: Vec<Option<usize>>,
    head_flying: Option<usize>,
    /// Per attribute: (number, raw column, normalized column).
    attributes: Vec<(u8, Option<usize>, Option<usize>)>,
}

fn columns(header: &csv::ByteRecord) -> Result<Columns, Error> {
    let names: Vec<&[u8]> = header
        .iter()
        .map(|h| h.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(h).trim_ascii())
        .collect();
    let column = |name: &str| names.iter().position(|h| *h == name.as_bytes());
    let mut attributes: Vec<(u8, Option<usize>, Option<usize>)> = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let Some(rest) = name.strip_prefix(b"smart_") else {
            continue;
        };
        let Some(split) = rest.iter().position(|&b| b == b'_') else {
            continue;
        };
        let (number, kind) = rest.split_at(split);
        let Some(number) = std::str::from_utf8(number)
            .ok()
            .and_then(|n| n.parse::<u8>().ok())
        else {
            continue;
        };
        let at = if let Some(at) = attributes.iter().position(|a| a.0 == number) {
            at
        } else {
            attributes.push((number, None, None));
            attributes.len() - 1
        };
        if let Some(entry) = attributes.get_mut(at) {
            match kind {
                b"_raw" => entry.1 = Some(i),
                b"_normalized" => entry.2 = Some(i),
                _ => {}
            }
        }
    }
    attributes.sort_unstable_by_key(|a| a.0);
    Ok(Columns {
        serial: column("serial_number").ok_or(Error::Column("serial_number"))?,
        model: column("model").ok_or(Error::Column("model"))?,
        failure: column("failure").ok_or(Error::Column("failure"))?,
        capacity: column("capacity_bytes"),
        measures: measures::ALL
            .iter()
            .map(|m| {
                m.attributes
                    .first()
                    .and_then(|a| column(&format!("smart_{a}_raw")))
            })
            .collect(),
        head_flying: column("smart_240_raw"),
        attributes,
    })
}

/// Adds a row's attributes to its model's counts: each raw value decoded and bucketed, each normalized one in
/// tens.
fn count_attributes(
    counts: &mut [Count],
    attributes: &[(u8, Option<usize>, Option<usize>)],
    decodings: &[Decoding],
    record: &csv::ByteRecord,
    failure: bool,
) {
    for ((slots, &(_, raw, normalized)), decoding) in counts
        .as_chunks_mut::<ATTRIBUTE_SLOTS>()
        .0
        .iter_mut()
        .zip(attributes)
        .zip(decodings)
    {
        let mut add = |slot: usize| {
            if let Some(c) = slots.get_mut(slot) {
                c[0] += 1;
                c[1] += u32::from(failure);
            }
        };
        if let Some(bucket) = raw
            .and_then(|c| record.get(c))
            .and_then(number)
            .and_then(|v| decoding.bucket(v))
        {
            add(bucket);
        }
        if let Some(v) = normalized.and_then(|c| record.get(c)).and_then(number) {
            add(RAW_BUCKETS + normalized_bucket(v));
        }
    }
}

/// Reads one day's CSV.
pub fn read(reader: impl Read, day: i64) -> Result<Day, Error> {
    let mut csv = csv::ReaderBuilder::new().flexible(true).from_reader(reader);
    let cols = columns(csv.byte_headers()?)?;

    let mut models: Vec<String> = Vec::new();
    let mut kinds: Vec<Kind> = Vec::new();
    // Per model, each attribute's decoding.
    let mut decodings: Vec<Vec<Decoding>> = Vec::new();
    let mut counts: Vec<Vec<Count>> = Vec::new();
    // Each model name's index and kind.
    let mut index: HashMap<Vec<u8>, (u32, Kind)> = HashMap::new();
    let mut rows = Vec::new();
    let mut record = csv::ByteRecord::new();
    while csv.read_byte_record(&mut record)? {
        let (Some(s), Some(m)) = (record.get(cols.serial), record.get(cols.model)) else {
            continue;
        };
        let s = s.trim_ascii();
        let m = m.trim_ascii();
        if s.is_empty() || m.is_empty() {
            continue;
        }
        let (model, kind) = if let Some(&known) = index.get(m) {
            known
        } else {
            let name = model::clean(&String::from_utf8_lossy(m));
            let kind = Kind {
                seagate_hdd: model::seagate_hdd(&model::key(&name)),
                ssd: model::ssd(&name),
            };
            let known = (u32::try_from(models.len()).unwrap_or(u32::MAX), kind);
            models.push(name);
            kinds.push(kind);
            decodings.push(
                cols.attributes
                    .iter()
                    .map(|a| measures::attribute_decoding(a.0, kind))
                    .collect(),
            );
            counts.push(vec![[0; 2]; cols.attributes.len() * ATTRIBUTE_SLOTS]);
            index.insert(m.to_vec(), known);
            known
        };
        let failure = record.get(cols.failure).and_then(number) == Some(1);
        let mut values = [NONE; measures::N];
        for ((value, measure), col) in values.iter_mut().zip(measures::ALL).zip(&cols.measures) {
            if let Some(raw) = col.and_then(|c| record.get(c)).and_then(number) {
                *value = measure.decode(raw, kind);
            }
        }
        if kind.seagate_hdd
            && let Some(flying) = cols
                .head_flying
                .and_then(|c| record.get(c))
                .and_then(number)
            && let Some(hours) = values.get_mut(measures::POWER_ON_HOURS)
        {
            *hours = measures::seagate_power_on_hours(*hours, flying);
        }
        let get = |i: usize| values.get(i).copied().unwrap_or(NONE);
        let workload = measures::workload(
            get(measures::WRITTEN_TB),
            get(measures::READ_TB),
            get(measures::POWER_ON_HOURS),
        );
        if let Some(w) = values.get_mut(measures::WORKLOAD) {
            *w = workload;
        }
        if let (Some(model_counts), Some(decodings)) = (
            counts.get_mut(model as usize),
            decodings.get(model as usize),
        ) {
            count_attributes(model_counts, &cols.attributes, decodings, &record, failure);
        }
        rows.push(Row {
            serial: String::from_utf8_lossy(s).into(),
            model,
            failure,
            capacity: cols
                .capacity
                .and_then(|c| record.get(c))
                .and_then(number)
                .unwrap_or(0),
            values,
        });
    }
    Ok(Day {
        day,
        models,
        kinds,
        rows,
        attributes: cols.attributes.iter().map(|a| a.0).collect(),
        counts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_day() {
        let csv = "\u{feff}date,serial_number,model,capacity_bytes,failure,smart_1_normalized,smart_1_raw,smart_5_raw,smart_9_raw,smart_188_raw,smart_197_raw,smart_194_raw,smart_190_raw,smart_240_raw,smart_241_raw,smart_242_raw\n\
            2026-09-30,TEST0001,ST12000NM0008,12000138625024,0,83,858993459200,0,2739,12885098499,,36,403898396,80774,160475805144,700226741606\n\
            2026-09-30,TEST0002,WDC  WUH721414ALE6L4,14000519643136,1,100,12,8.0,20000,,3,193274839068,,,,\n\
            2026-09-30,,WDC WUH721414ALE6L4,14000519643136,0,,,,,,,,,,,\n";
        let day = read(csv.as_bytes(), 7).unwrap();
        assert_eq!(day.day, 7);
        assert_eq!(day.models, ["ST12000NM0008", "WDC WUH721414ALE6L4"]);
        assert_eq!(day.rows.len(), 2);
        let [a, b] = &day.rows[..] else { panic!() };
        let v = |row: &Row, name: &str| {
            let i = measures::ALL.iter().position(|m| m.name == name).unwrap();
            row.values[i]
        };
        assert!(!a.failure && b.failure);
        assert_eq!(a.capacity, 12_000_138_625_024);
        assert_eq!(v(a, "read_errors"), 200);
        assert_eq!(v(a, "command_timeouts"), 3);
        assert_eq!(v(a, "pending_sectors"), NONE);
        assert_eq!(v(a, "temperature"), 36);
        // Attribute 9 restarted: the head-flying hours count.
        assert_eq!(v(a, "power_on_hours"), 80_774);
        assert_eq!(v(a, "written_tb"), 82);
        assert_eq!(v(a, "read_tb"), 358);
        assert_eq!(v(a, "workload_tb_per_year"), (82 + 358) * 8766 / 80_774);
        assert_eq!(v(b, "read_errors"), 12);
        assert_eq!(v(b, "reallocated_sectors"), 8);
        assert_eq!(v(b, "pending_sectors"), 3);
        assert_eq!(v(b, "temperature"), 28);
        assert_eq!(v(b, "spin_retries"), NONE);

        // Every attribute is counted per model, raw (decoded) and normalized.
        assert_eq!(day.attributes, [1, 5, 9, 188, 190, 194, 197, 240, 241, 242]);
        let slot = |model: usize, attribute: u8, slot: usize| {
            let at = day.attributes.iter().position(|&a| a == attribute).unwrap();
            day.counts[model][at * ATTRIBUTE_SLOTS + slot]
        };
        let log2 = |v: u64| v.bit_width() as usize;
        // Seagate's 200 read errors (in bits 32-47), not the 858 billion of the raw value.
        assert_eq!(slot(0, 1, log2(200)), [1, 0]);
        assert_eq!(slot(0, 1, RAW_BUCKETS + 8), [1, 0]);
        assert_eq!(slot(1, 1, log2(12)), [1, 1]);
        assert_eq!(slot(1, 1, RAW_BUCKETS + 10), [1, 1]);
        assert_eq!(slot(1, 197, log2(3)), [1, 1]);
        assert_eq!(slot(0, 188, log2(3)), [1, 0]);
        // Temperatures by °C: 36 plain, 28 from 0x2D_0014_001C (28, lowest 20, highest 45); 0x1813_001C is 28.
        assert_eq!(slot(0, 194, 36), [1, 0]);
        assert_eq!(slot(1, 194, 28), [1, 1]);
        assert_eq!(slot(0, 190, 28), [1, 0]);
        assert_eq!(slot(0, 240, log2(80_774)), [1, 0]);
        assert_eq!(slot(1, 240, 0), [0, 0]);
        assert!(day.kinds[0].seagate_hdd && !day.kinds[1].seagate_hdd);
    }

    #[test]
    fn buckets() {
        let raw = |v| Decoding::Raw.bucket(v).unwrap();
        assert_eq!(raw(0), 0);
        assert_eq!(raw(1), 1);
        assert_eq!(raw(2), 2);
        assert_eq!(raw(3), 2);
        assert_eq!(raw(4), 3);
        assert_eq!(raw(u64::MAX), 64);
        assert!(raw(u64::MAX) < RAW_BUCKETS);
        assert_eq!(Decoding::Celsius.bucket(0x002D_0014_001C), Some(28));
        assert_eq!(Decoding::Percent.bucket(100), Some(100));
        assert!(usize::try_from(measures::LINEAR_MAX).unwrap() < RAW_BUCKETS);
        assert_eq!(normalized_bucket(0), 0);
        assert_eq!(normalized_bucket(100), 10);
        assert_eq!(normalized_bucket(253), 25);
        assert_eq!(normalized_bucket(1000), 25);
    }

    #[test]
    fn numbers() {
        assert_eq!(number(b" 42 "), Some(42));
        assert_eq!(number(b"42.0"), Some(42));
        assert_eq!(number(b"42.5"), None);
        assert_eq!(number(b""), None);
        assert_eq!(number(b"-1"), None);
    }
}
