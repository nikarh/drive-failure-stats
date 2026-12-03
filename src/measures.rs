//! The generic measures: SMART attributes decoded into numbers that mean the same for every vendor.
//!
//! Spindle decodes a disk's attributes the same way before looking a value up, so this table is the contract
//! between the two. It is also in the README.

use serde::Serialize;

/// A value that is missing (empty in the data, or not a sensible number after decoding).
pub const NONE: u32 = u32::MAX;

/// What a measure says about a drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    /// The surface: sectors that couldn't be read or were replaced.
    Media,
    /// The link to the host: cable, connector, controller.
    Interface,
    /// Heads and motor.
    Mechanical,
    /// How much and how the drive was used: age, temperature, cycles.
    Usage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Decode {
    /// The low 32 bits: a plain count (some vendors put other things in the upper bytes).
    Count,
    /// Read and seek error rates. Seagate: errors in bits 32-47, operations below. Others (WD, HGST, Toshiba)
    /// pack 16-bit fields: the count is the low 16 bits.
    Rate,
    /// The low 16 bits: WD and HGST pack other 16-bit fields above the count (spin retries).
    Low16,
    /// Seagate's command timeouts: three 16-bit counters, of which the lowest is the count (as Spindle reads it).
    PackedTimeouts,
    /// Power-on hours, low 32 bits; more than 25 years means another unit (minutes) and is dropped.
    Hours,
    /// The low byte, °C; outside 1-99 is dropped.
    Celsius,
}

pub struct Measure {
    pub name: &'static str,
    pub attribute: u8,
    pub group: Group,
    pub unit: &'static str,
    /// The lower bound of each range, in the measure's unit.
    pub bounds: &'static [u32],
    decode: Decode,
}

const COUNTS: &[u32] = &[0, 1, 8, 64, 512];
const HOURS_A_YEAR: u32 = 8766;
const YEARS: &[u32] = &[
    0,
    HOURS_A_YEAR,
    2 * HOURS_A_YEAR,
    3 * HOURS_A_YEAR,
    4 * HOURS_A_YEAR,
    5 * HOURS_A_YEAR,
    6 * HOURS_A_YEAR,
    7 * HOURS_A_YEAR,
    8 * HOURS_A_YEAR,
    10 * HOURS_A_YEAR,
];

const fn counter(name: &'static str, attribute: u8, group: Group, unit: &'static str) -> Measure {
    Measure {
        name,
        attribute,
        group,
        unit,
        bounds: COUNTS,
        decode: Decode::Count,
    }
}

/// Every measure, in the order the data and the JSON hold them.
pub const ALL: &[Measure] = &[
    counter("reallocated_sectors", 5, Group::Media, "sectors"),
    counter("reallocation_events", 196, Group::Media, "events"),
    counter("pending_sectors", 197, Group::Media, "sectors"),
    counter("uncorrectable_sectors", 198, Group::Media, "sectors"),
    counter("reported_uncorrectable", 187, Group::Media, "errors"),
    counter("end_to_end_errors", 184, Group::Media, "errors"),
    Measure {
        name: "read_errors",
        attribute: 1,
        group: Group::Media,
        unit: "errors",
        bounds: COUNTS,
        decode: Decode::Rate,
    },
    Measure {
        name: "seek_errors",
        attribute: 7,
        group: Group::Mechanical,
        unit: "errors",
        bounds: COUNTS,
        decode: Decode::Rate,
    },
    Measure {
        name: "spin_retries",
        attribute: 10,
        group: Group::Mechanical,
        unit: "retries",
        bounds: COUNTS,
        decode: Decode::Low16,
    },
    counter("high_fly_writes", 189, Group::Mechanical, "writes"),
    Measure {
        name: "command_timeouts",
        attribute: 188,
        group: Group::Interface,
        unit: "timeouts",
        bounds: COUNTS,
        decode: Decode::PackedTimeouts,
    },
    counter("crc_errors", 199, Group::Interface, "errors"),
    Measure {
        name: "power_on_hours",
        attribute: 9,
        group: Group::Usage,
        unit: "hours",
        bounds: YEARS,
        decode: Decode::Hours,
    },
    Measure {
        name: "temperature",
        attribute: 194,
        group: Group::Usage,
        unit: "°C",
        bounds: &[0, 25, 30, 35, 40, 45, 50],
        decode: Decode::Celsius,
    },
    Measure {
        name: "load_cycles",
        attribute: 193,
        group: Group::Usage,
        unit: "cycles",
        bounds: &[0, 1000, 10_000, 50_000, 100_000, 300_000, 600_000],
        decode: Decode::Count,
    },
    Measure {
        name: "start_stops",
        attribute: 4,
        group: Group::Usage,
        unit: "starts",
        bounds: &[0, 10, 50, 200, 1000, 10_000],
        decode: Decode::Count,
    },
    Measure {
        name: "power_cycles",
        attribute: 12,
        group: Group::Usage,
        unit: "cycles",
        bounds: &[0, 10, 50, 200, 1000],
        decode: Decode::Count,
    },
];

/// The power-on hours: checked against how long the drive has been in the data.
pub const POWER_ON_HOURS: usize = 12;

/// The number of measures.
pub const N: usize = ALL.len();
/// The most ranges a measure has.
pub const MAX_RANGES: usize = 10;

impl Measure {
    /// The measure's value from the attribute's raw value, or [`NONE`].
    #[must_use]
    pub fn decode(&self, raw: u64, seagate_hdd: bool) -> u32 {
        let low32 = |v: u64| u32::try_from(v & 0xFFFF_FFFF).unwrap_or(NONE);
        match self.decode {
            Decode::Rate if seagate_hdd => low32((raw >> 32) & 0xFFFF),
            Decode::Rate | Decode::Low16 => low32(raw & 0xFFFF),
            Decode::PackedTimeouts if raw > 0xFFFF && raw >> 48 == 0 => low32(raw & 0xFFFF),
            // NONE itself is never a value.
            Decode::Count | Decode::PackedTimeouts => low32(raw).min(NONE - 1),
            Decode::Hours => match low32(raw) {
                h if h <= 25 * HOURS_A_YEAR => h,
                _ => NONE,
            },
            Decode::Celsius => match low32(raw & 0xFF) {
                t @ 1..=99 => t,
                _ => NONE,
            },
        }
    }

    /// The range a value is in.
    #[must_use]
    pub fn range(&self, value: u32) -> usize {
        self.bounds
            .partition_point(|&b| b <= value)
            .saturating_sub(1)
    }
}

/// A Seagate hard disk's power-on hours: the larger of attribute 9 (`hours`, decoded) and its head-flying hours
/// (240, raw), since 9 restarts from zero on some firmware.
#[must_use]
pub fn seagate_power_on_hours(hours: u32, head_flying_raw: u64) -> u32 {
    let flying = ALL
        .get(POWER_ON_HOURS)
        .map_or(NONE, |m| m.decode(head_flying_raw, true));
    match (hours, flying) {
        (NONE, f) => f,
        (h, NONE) => h,
        (h, f) => h.max(f),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn by_name(name: &str) -> &'static Measure {
        ALL.iter().find(|m| m.name == name).unwrap()
    }

    #[test]
    fn table() {
        assert!(
            ALL.iter()
                .all(|m| m.bounds.len() <= MAX_RANGES && m.bounds.first() == Some(&0))
        );
        assert!(ALL.iter().all(|m| m.bounds.windows(2).all(|w| w[0] < w[1])));
        assert_eq!(ALL[POWER_ON_HOURS].name, "power_on_hours");
        let mut attributes: Vec<u8> = ALL.iter().map(|m| m.attribute).collect();
        attributes.sort_unstable();
        attributes.dedup();
        assert_eq!(attributes.len(), N);
    }

    #[test]
    fn decoding() {
        // Seagate's read error rate: 3 errors in 200 million operations; elsewhere a plain count.
        let raw = (3 << 32) | 0x0beb_c200;
        assert_eq!(by_name("read_errors").decode(raw, true), 3);
        assert_eq!(by_name("read_errors").decode(12, false), 12);
        // WD and HGST: 16-bit fields.
        assert_eq!(by_name("read_errors").decode(0x0033_0017, false), 0x17);
        assert_eq!(by_name("seek_errors").decode(0x0008_0000, false), 0);
        assert_eq!(by_name("spin_retries").decode(0x0001_0005_0001, false), 1);
        // Seagate's three packed command-timeout counters (3 3 3).
        assert_eq!(by_name("command_timeouts").decode(12_885_098_499, true), 3);
        assert_eq!(by_name("command_timeouts").decode(7, false), 7);
        assert_eq!(by_name("temperature").decode(0x0014_0032_0024, false), 36);
        assert_eq!(by_name("temperature").decode(0, false), NONE);
        assert_eq!(by_name("power_on_hours").decode(53_007, true), 53_007);
        assert_eq!(by_name("power_on_hours").decode(3_000_000, false), NONE);
        assert_eq!(
            by_name("reallocated_sectors").decode((1 << 40) | 5, false),
            5
        );
    }

    #[test]
    fn seagate_hours() {
        assert_eq!(seagate_power_on_hours(2739, 80_774), 80_774);
        assert_eq!(seagate_power_on_hours(5000, 4990), 5000);
        assert_eq!(seagate_power_on_hours(NONE, 4990), 4990);
        assert_eq!(seagate_power_on_hours(5000, 1 << 40), 5000);
    }

    #[test]
    fn ranges() {
        let m = by_name("pending_sectors");
        assert_eq!(m.range(0), 0);
        assert_eq!(m.range(1), 1);
        assert_eq!(m.range(7), 1);
        assert_eq!(m.range(8), 2);
        assert_eq!(m.range(100_000), 4);
        assert_eq!(by_name("power_on_hours").range(9000), 1);
    }
}
