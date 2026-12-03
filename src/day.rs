//! One day's CSV: a row per drive in service that day.

use std::collections::HashMap;
use std::io::Read;

use crate::measures::{self, NONE};
use crate::model;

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

/// Reads one day's CSV.
pub fn read(reader: impl Read, day: i64) -> Result<Day, Error> {
    let mut csv = csv::ReaderBuilder::new().flexible(true).from_reader(reader);
    let header = csv.byte_headers()?.clone();
    let column = |name: &str| {
        header.iter().position(|h| {
            let h = h.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(h);
            h.trim_ascii() == name.as_bytes()
        })
    };
    let serial = column("serial_number").ok_or(Error::Column("serial_number"))?;
    let model_col = column("model").ok_or(Error::Column("model"))?;
    let failure = column("failure").ok_or(Error::Column("failure"))?;
    let capacity = column("capacity_bytes");
    // Seagate's head-flying hours: their attribute 9 restarts from zero on some firmware after about 78,000 hours.
    let head_flying = column("smart_240_raw");
    let attributes: Vec<Option<usize>> = measures::ALL
        .iter()
        .map(|m| column(&format!("smart_{}_raw", m.attribute)))
        .collect();

    let mut models: Vec<String> = Vec::new();
    // Each model name's index, and whether it is a Seagate hard disk.
    let mut index: HashMap<Vec<u8>, (u32, bool)> = HashMap::new();
    let mut rows = Vec::new();
    let mut record = csv::ByteRecord::new();
    while csv.read_byte_record(&mut record)? {
        let (Some(s), Some(m)) = (record.get(serial), record.get(model_col)) else {
            continue;
        };
        let s = s.trim_ascii();
        let m = m.trim_ascii();
        if s.is_empty() || m.is_empty() {
            continue;
        }
        let (model, is_seagate) = if let Some(&known) = index.get(m) {
            known
        } else {
            let name = model::clean(&String::from_utf8_lossy(m));
            let known = (
                u32::try_from(models.len()).unwrap_or(u32::MAX),
                model::seagate_hdd(&model::key(&name)),
            );
            models.push(name);
            index.insert(m.to_vec(), known);
            known
        };
        let mut values = [NONE; measures::N];
        for ((value, measure), col) in values.iter_mut().zip(measures::ALL).zip(&attributes) {
            if let Some(raw) = col.and_then(|c| record.get(c)).and_then(number) {
                *value = measure.decode(raw, is_seagate);
            }
        }
        if is_seagate
            && let Some(flying) = head_flying.and_then(|c| record.get(c)).and_then(number)
            && let Some(hours) = values.get_mut(measures::POWER_ON_HOURS)
        {
            let flying = measures::seagate_power_on_hours(*hours, flying);
            *hours = flying;
        }
        rows.push(Row {
            serial: String::from_utf8_lossy(s).into(),
            model,
            failure: record.get(failure).and_then(number) == Some(1),
            capacity: capacity
                .and_then(|c| record.get(c))
                .and_then(number)
                .unwrap_or(0),
            values,
        });
    }
    Ok(Day { day, models, rows })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_day() {
        let csv = "\u{feff}date,serial_number,model,capacity_bytes,failure,smart_1_raw,smart_5_raw,smart_188_raw,smart_197_raw,smart_194_raw\n\
            2026-09-30,TEST0001,ST12000NM0008,12000138625024,0,858993459200,0,12885098499,,36\n\
            2026-09-30,TEST0002,WDC  WUH721414ALE6L4,14000519643136,1,12,8.0,,3,0\n\
            2026-09-30,,WDC WUH721414ALE6L4,14000519643136,0,,,,,\n";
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
        assert_eq!(v(b, "read_errors"), 12);
        assert_eq!(v(b, "reallocated_sectors"), 8);
        assert_eq!(v(b, "pending_sectors"), 3);
        assert_eq!(v(b, "temperature"), NONE);
        assert_eq!(v(b, "spin_retries"), NONE);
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
