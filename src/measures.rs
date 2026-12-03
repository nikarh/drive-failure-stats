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
    /// Heads, motor, the sealed enclosure.
    Mechanical,
    /// How much and how the drive was used: age, temperature, cycles, data moved.
    Usage,
}

/// What decoding depends on besides the raw value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Kind {
    /// A Seagate hard disk (`ST` and a digit).
    pub seagate_hdd: bool,
    pub ssd: bool,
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
    /// Command timeouts: Seagate and WD pack three 16-bit counters, of which the lowest is the count (as Spindle
    /// reads it).
    PackedTimeouts,
    /// Power-on hours, low 32 bits; more than 25 years means another unit (minutes) and is dropped. Seagate hard
    /// disks: see [`seagate_power_on_hours`].
    Hours,
    /// The low byte, °C; outside 1-99 is dropped.
    Celsius,
    /// A percentage in the low 16 bits (WD and HGST repeat it above); above 100 is dropped.
    Percent,
    /// 512-byte sectors in the low 48 bits, as whole terabytes. Hard disks only: SSDs count in units of their own.
    Terabytes,
    /// Computed from other measures (see [`workload`]).
    Derived,
}

pub struct Measure {
    pub name: &'static str,
    /// The attributes it comes from; the first is the one decoded.
    pub attributes: &'static [u8],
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
const TERABYTES: &[u32] = &[0, 25, 100, 250, 500, 1000, 2000, 4000];

const fn measure(
    name: &'static str,
    attributes: &'static [u8],
    group: Group,
    unit: &'static str,
    bounds: &'static [u32],
    decode: Decode,
) -> Measure {
    Measure {
        name,
        attributes,
        group,
        unit,
        bounds,
        decode,
    }
}

/// Every measure, in the order the data and the JSON hold them.
pub const ALL: &[Measure] = &[
    measure(
        "reallocated_sectors",
        &[5],
        Group::Media,
        "sectors",
        COUNTS,
        Decode::Count,
    ),
    measure(
        "reallocation_events",
        &[196],
        Group::Media,
        "events",
        COUNTS,
        Decode::Count,
    ),
    measure(
        "pending_sectors",
        &[197],
        Group::Media,
        "sectors",
        COUNTS,
        Decode::Count,
    ),
    measure(
        "uncorrectable_sectors",
        &[198],
        Group::Media,
        "sectors",
        COUNTS,
        Decode::Count,
    ),
    measure(
        "reported_uncorrectable",
        &[187],
        Group::Media,
        "errors",
        COUNTS,
        Decode::Count,
    ),
    measure(
        "end_to_end_errors",
        &[184],
        Group::Media,
        "errors",
        COUNTS,
        Decode::Count,
    ),
    measure(
        "read_errors",
        &[1],
        Group::Media,
        "errors",
        COUNTS,
        Decode::Rate,
    ),
    measure(
        "seek_errors",
        &[7],
        Group::Mechanical,
        "errors",
        COUNTS,
        Decode::Rate,
    ),
    measure(
        "spin_retries",
        &[10],
        Group::Mechanical,
        "retries",
        COUNTS,
        Decode::Low16,
    ),
    measure(
        "high_fly_writes",
        &[189],
        Group::Mechanical,
        "writes",
        COUNTS,
        Decode::Count,
    ),
    measure(
        "helium_percent",
        &[22],
        Group::Mechanical,
        "%",
        &[0, 50, 75, 90, 100],
        Decode::Percent,
    ),
    measure(
        "command_timeouts",
        &[188],
        Group::Interface,
        "timeouts",
        COUNTS,
        Decode::PackedTimeouts,
    ),
    measure(
        "crc_errors",
        &[199],
        Group::Interface,
        "errors",
        COUNTS,
        Decode::Count,
    ),
    measure(
        "power_on_hours",
        &[9, 240],
        Group::Usage,
        "hours",
        YEARS,
        Decode::Hours,
    ),
    measure(
        "temperature",
        &[194],
        Group::Usage,
        "°C",
        &[0, 25, 30, 35, 40, 45, 50],
        Decode::Celsius,
    ),
    measure(
        "load_cycles",
        &[193],
        Group::Usage,
        "cycles",
        &[0, 1000, 10_000, 50_000, 100_000, 300_000, 600_000],
        Decode::Count,
    ),
    measure(
        "start_stops",
        &[4],
        Group::Usage,
        "starts",
        &[0, 10, 50, 200, 1000, 10_000],
        Decode::Count,
    ),
    measure(
        "power_cycles",
        &[12],
        Group::Usage,
        "cycles",
        &[0, 10, 50, 200, 1000],
        Decode::Count,
    ),
    measure(
        "power_off_retracts",
        &[192],
        Group::Usage,
        "retracts",
        &[0, 10, 100, 1000, 10_000],
        Decode::Count,
    ),
    measure(
        "written_tb",
        &[241],
        Group::Usage,
        "TB",
        TERABYTES,
        Decode::Terabytes,
    ),
    measure(
        "read_tb",
        &[242],
        Group::Usage,
        "TB",
        TERABYTES,
        Decode::Terabytes,
    ),
    measure(
        "workload_tb_per_year",
        &[241, 242, 9],
        Group::Usage,
        "TB/year",
        &[0, 25, 50, 100, 200, 300, 550],
        Decode::Derived,
    ),
];

/// The number of measures.
pub const N: usize = ALL.len();
/// The most ranges a measure has.
pub const MAX_RANGES: usize = 10;

#[expect(clippy::indexing_slicing, reason = "a const fn; i < N")]
const fn index(name: &str) -> usize {
    let mut i = 0;
    while i < N {
        if ALL[i].name.eq_ignore_ascii_case(name) {
            return i;
        }
        i += 1;
    }
    panic!("no such measure");
}

/// Measures other code treats specially.
pub const POWER_ON_HOURS: usize = index("power_on_hours");
pub const WRITTEN_TB: usize = index("written_tb");
pub const READ_TB: usize = index("read_tb");
pub const WORKLOAD: usize = index("workload_tb_per_year");

impl Measure {
    /// The measure's value from its first attribute's raw value, or [`NONE`].
    #[must_use]
    pub fn decode(&self, raw: u64, kind: Kind) -> u32 {
        let low32 = |v: u64| u32::try_from(v & 0xFFFF_FFFF).unwrap_or(NONE);
        match self.decode {
            Decode::Rate if kind.seagate_hdd => low32((raw >> 32) & 0xFFFF),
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
            Decode::Percent => match low32(raw & 0xFFFF) {
                p @ 0..=100 => p,
                _ => NONE,
            },
            Decode::Terabytes if !kind.ssd => {
                low32((raw & 0xFFFF_FFFF_FFFF) * 512 / 1_000_000_000_000)
            }
            Decode::Terabytes | Decode::Derived => NONE,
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
        .map_or(NONE, |m| m.decode(head_flying_raw, Kind::default()));
    match (hours, flying) {
        (NONE, f) => f,
        (h, NONE) => h,
        (h, f) => h.max(f),
    }
}

/// Terabytes written and read a year, from at least half a year of power-on hours.
#[must_use]
pub fn workload(written: u32, read: u32, hours: u32) -> u32 {
    if written == NONE || read == NONE || hours == NONE || hours < HOURS_A_YEAR / 2 {
        return NONE;
    }
    let tb = u64::from(written) + u64::from(read);
    u32::try_from(tb * u64::from(HOURS_A_YEAR) / u64::from(hours)).unwrap_or(NONE - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn by_name(name: &str) -> &'static Measure {
        ALL.iter().find(|m| m.name == name).unwrap()
    }

    const SEAGATE: Kind = Kind {
        seagate_hdd: true,
        ssd: false,
    };
    const OTHER: Kind = Kind {
        seagate_hdd: false,
        ssd: false,
    };
    const SSD: Kind = Kind {
        seagate_hdd: false,
        ssd: true,
    };

    #[test]
    fn table() {
        assert!(
            ALL.iter()
                .all(|m| m.bounds.len() <= MAX_RANGES && m.bounds.first() == Some(&0))
        );
        assert!(ALL.iter().all(|m| m.bounds.windows(2).all(|w| w[0] < w[1])));
        assert!(ALL.iter().all(|m| !m.attributes.is_empty()));
        let mut names: Vec<&str> = ALL.iter().map(|m| m.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), N);
        assert_eq!(ALL[POWER_ON_HOURS].name, "power_on_hours");
        assert_eq!(ALL[WORKLOAD].attributes, [241, 242, 9]);
    }

    #[test]
    fn decoding() {
        // Seagate's read error rate: 3 errors in 200 million operations; elsewhere a plain count.
        let raw = (3 << 32) | 0x0beb_c200;
        assert_eq!(by_name("read_errors").decode(raw, SEAGATE), 3);
        assert_eq!(by_name("read_errors").decode(12, OTHER), 12);
        // WD and HGST: 16-bit fields.
        assert_eq!(by_name("read_errors").decode(0x0033_0017, OTHER), 0x17);
        assert_eq!(by_name("seek_errors").decode(0x0008_0000, OTHER), 0);
        assert_eq!(by_name("spin_retries").decode(0x0001_0005_0001, OTHER), 1);
        // Three packed command-timeout counters (3 3 3).
        assert_eq!(
            by_name("command_timeouts").decode(12_885_098_499, SEAGATE),
            3
        );
        assert_eq!(by_name("command_timeouts").decode(7, OTHER), 7);
        assert_eq!(by_name("temperature").decode(0x0014_0032_0024, OTHER), 36);
        assert_eq!(by_name("temperature").decode(0, OTHER), NONE);
        assert_eq!(by_name("power_on_hours").decode(53_007, SEAGATE), 53_007);
        assert_eq!(by_name("power_on_hours").decode(3_000_000, OTHER), NONE);
        assert_eq!(
            by_name("reallocated_sectors").decode((1 << 40) | 5, OTHER),
            5
        );
        // Helium: WD writes 100 twice (0x640064).
        assert_eq!(by_name("helium_percent").decode(0x0064_0064, OTHER), 100);
        assert_eq!(by_name("helium_percent").decode(0x0061, OTHER), 97);
        assert_eq!(by_name("helium_percent").decode(0x0123, OTHER), NONE);
        // 160 billion sectors are 82 TB; SSDs count otherwise.
        assert_eq!(by_name("written_tb").decode(160_475_805_144, SEAGATE), 82);
        assert_eq!(by_name("written_tb").decode(160_475_805_144, SSD), NONE);
        assert_eq!(by_name("workload_tb_per_year").decode(1, OTHER), NONE);
    }

    #[test]
    fn derived() {
        assert_eq!(seagate_power_on_hours(2739, 80_774), 80_774);
        assert_eq!(seagate_power_on_hours(5000, 4990), 5000);
        assert_eq!(seagate_power_on_hours(NONE, 4990), 4990);
        assert_eq!(seagate_power_on_hours(5000, 1 << 40), 5000);
        // 100 TB written and 200 read in two years.
        assert_eq!(workload(100, 200, 2 * HOURS_A_YEAR), 150);
        assert_eq!(workload(100, 200, 100), NONE);
        assert_eq!(workload(100, NONE, 2 * HOURS_A_YEAR), NONE);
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
