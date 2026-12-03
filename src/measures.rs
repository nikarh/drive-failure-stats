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

/// How an attribute's raw value is decoded before it is counted in the model's attribute buckets. The measures
/// decode their first attribute the same way; Spindle applies the decoding named in the JSON to a disk's raw value
/// to find its bucket.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Decoding {
    /// No rule: the raw value as it is.
    Raw,
    /// The low 32 bits.
    Low32,
    /// The low 16 bits.
    Low16,
    /// Seagate's error rates (1, 7): bits 32-47 count errors, the low 32 bits operations.
    SeagateErrors,
    /// Three 16-bit counters (a value above 16 bits with nothing above bit 47): the low 16 bits. Else the low 32
    /// bits.
    Timeouts,
    /// The low 32 bits, in hours; more than 25 years is another unit and has no value.
    Hours,
    /// The low byte, °C (higher bytes hold the lowest and highest ever seen); outside 1-99 has no value.
    Celsius,
    /// The low 16 bits, a percentage; above 100 has no value.
    Percent,
    /// 512-byte sectors in the low 48 bits, in whole terabytes.
    Terabytes,
}

/// How the decoded values of an attribute are bucketed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Buckets {
    /// Powers of two: bucket 0 is 0, bucket k is 2^(k-1) to 2^k - 1.
    Log2,
    /// The value itself: bucket k is k (values up to [`LINEAR_MAX`]).
    Linear,
}

/// The largest value [`Buckets::Linear`] holds: every decoding bucketed linearly stops at 100.
pub const LINEAR_MAX: u64 = 100;

impl Decoding {
    /// Every decoding, for the JSON's description of them.
    pub const ALL: [Self; 9] = [
        Self::Raw,
        Self::Low32,
        Self::Low16,
        Self::SeagateErrors,
        Self::Timeouts,
        Self::Hours,
        Self::Celsius,
        Self::Percent,
        Self::Terabytes,
    ];

    /// The decoded value, or `None` when the raw value doesn't make one.
    #[must_use]
    pub fn apply(self, raw: u64) -> Option<u64> {
        let low32 = raw & 0xFFFF_FFFF;
        match self {
            Self::Raw => Some(raw),
            Self::Low16 => Some(raw & 0xFFFF),
            Self::SeagateErrors => Some((raw >> 32) & 0xFFFF),
            Self::Timeouts if raw > 0xFFFF && raw >> 48 == 0 => Some(raw & 0xFFFF),
            Self::Low32 | Self::Timeouts => Some(low32),
            Self::Hours => (low32 <= u64::from(25 * HOURS_A_YEAR)).then_some(low32),
            Self::Celsius => Some(raw & 0xFF).filter(|t| (1..=99).contains(t)),
            Self::Percent => Some(raw & 0xFFFF).filter(|&p| p <= 100),
            Self::Terabytes => Some((raw & 0xFFFF_FFFF_FFFF) * 512 / 1_000_000_000_000),
        }
    }

    /// How its values are bucketed: temperatures and percentages, small numbers whose every unit matters, by
    /// value; everything else, counts over many orders of magnitude, in powers of two.
    #[must_use]
    pub const fn buckets(self) -> Buckets {
        match self {
            Self::Celsius | Self::Percent => Buckets::Linear,
            _ => Buckets::Log2,
        }
    }

    /// The bucket of a raw value, or `None` when it decodes to nothing.
    #[must_use]
    pub fn bucket(self, raw: u64) -> Option<usize> {
        let value = self.apply(raw)?;
        match self.buckets() {
            Buckets::Log2 => Some(value.bit_width() as usize),
            Buckets::Linear => usize::try_from(value.min(LINEAR_MAX)).ok(),
        }
    }

    /// What it does, for the JSON.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::Raw => "the raw value as it is",
            Self::Low32 => "the low 32 bits",
            Self::Low16 => "the low 16 bits",
            Self::SeagateErrors => "bits 32-47 (the errors; the low 32 bits count operations)",
            Self::Timeouts => {
                "a value above 16 bits with nothing above bit 47 is three 16-bit counters: the low 16 bits; else \
                 the low 32 bits"
            }
            Self::Hours => "the low 32 bits, hours; above 25 years (219150 hours) has no value",
            Self::Celsius => {
                "the low byte, °C (the bytes above hold the lowest and highest seen); outside 1-99 has no value"
            }
            Self::Percent => "the low 16 bits, a percentage; above 100 has no value",
            Self::Terabytes => {
                "512-byte sectors in the low 48 bits, in whole terabytes (10^12 bytes, rounded down)"
            }
        }
    }
}

impl Decode {
    /// The decoding a measure applies for a kind of drive; `None` when it has no value for it.
    const fn decoding(self, kind: Kind) -> Option<Decoding> {
        match self {
            Self::Count => Some(Decoding::Low32),
            Self::Rate if kind.seagate_hdd => Some(Decoding::SeagateErrors),
            Self::Rate | Self::Low16 => Some(Decoding::Low16),
            Self::PackedTimeouts => Some(Decoding::Timeouts),
            Self::Hours => Some(Decoding::Hours),
            Self::Celsius => Some(Decoding::Celsius),
            Self::Percent => Some(Decoding::Percent),
            Self::Terabytes if !kind.ssd => Some(Decoding::Terabytes),
            Self::Terabytes | Self::Derived => None,
        }
    }
}

/// How an attribute's raw value is decoded for a kind of drive before it is bucketed: as the measure that decodes
/// it does (its first attribute), else [`Decoding::Raw`]. Besides the measures: 190 (airflow temperature) is
/// packed like 194, and Seagate's 240 (head-flying hours) is hours like 9.
#[must_use]
pub fn attribute_decoding(attribute: u8, kind: Kind) -> Decoding {
    let (attribute, extra) = match attribute {
        190 => (194, None),
        240 if kind.seagate_hdd => (240, Some(Decoding::Hours)),
        a => (a, None),
    };
    extra
        .or_else(|| {
            ALL.iter()
                .find(|m| m.attributes.first() == Some(&attribute))
                .and_then(|m| m.decode.decoding(kind))
        })
        .unwrap_or(Decoding::Raw)
}

impl Measure {
    /// The measure's value from its first attribute's raw value, or [`NONE`].
    #[must_use]
    pub fn decode(&self, raw: u64, kind: Kind) -> u32 {
        self.decode
            .decoding(kind)
            .and_then(|d| d.apply(raw))
            // NONE itself is never a value.
            .map_or(NONE, |v| u32::try_from(v).unwrap_or(NONE - 1).min(NONE - 1))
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
    fn attribute_decodings() {
        let bucket = |attribute, raw, kind| attribute_decoding(attribute, kind).bucket(raw);
        // Packed temperatures: current 28 °C, lowest 20, highest 45. 194 and 190 alike, by °C.
        for attribute in [194, 190] {
            assert_eq!(attribute_decoding(attribute, OTHER), Decoding::Celsius);
            assert_eq!(bucket(attribute, 0x002D_0014_001C, OTHER), Some(28));
            assert_eq!(bucket(attribute, 0x002D_0014_001C, SEAGATE), Some(28));
            assert_eq!(bucket(attribute, 0x002D_0014_0000, OTHER), None);
        }
        // Seagate's read and seek error rates: the errors in bits 32-47, bucketed in powers of two.
        assert_eq!(attribute_decoding(1, SEAGATE), Decoding::SeagateErrors);
        assert_eq!(attribute_decoding(7, SEAGATE), Decoding::SeagateErrors);
        assert_eq!(
            Decoding::SeagateErrors.apply((3 << 32) | 0x0beb_c200),
            Some(3)
        );
        assert_eq!(bucket(1, (3 << 32) | 0x0beb_c200, SEAGATE), Some(2));
        assert_eq!(bucket(7, 0x0beb_c200, SEAGATE), Some(0));
        // WD and HGST: 16-bit fields.
        assert_eq!(attribute_decoding(1, OTHER), Decoding::Low16);
        assert_eq!(Decoding::Low16.apply(0x0033_0017), Some(0x17));
        assert_eq!(attribute_decoding(10, OTHER), Decoding::Low16);
        // Command timeouts: three packed counters (WD, Seagate), else a plain count.
        assert_eq!(attribute_decoding(188, OTHER), Decoding::Timeouts);
        assert_eq!(Decoding::Timeouts.apply((2 << 32) | (1 << 16) | 3), Some(3));
        assert_eq!(Decoding::Timeouts.apply(12_885_098_499), Some(3));
        assert_eq!(Decoding::Timeouts.apply(7), Some(7));
        assert_eq!(Decoding::Timeouts.apply((1 << 48) | 5), Some(5));
        // Hours: 9 everywhere, 240 on Seagate hard disks; each by itself.
        assert_eq!(attribute_decoding(9, OTHER), Decoding::Hours);
        assert_eq!(attribute_decoding(240, SEAGATE), Decoding::Hours);
        assert_eq!(attribute_decoding(240, OTHER), Decoding::Raw);
        assert_eq!(bucket(9, 3_000_000, OTHER), None);
        assert_eq!(bucket(240, 0x8F7D_0000_1D4E, SEAGATE), Some(13));
        // Plain counts, helium, terabytes (hard disks only).
        assert_eq!(attribute_decoding(5, OTHER), Decoding::Low32);
        assert_eq!(attribute_decoding(22, OTHER), Decoding::Percent);
        assert_eq!(bucket(22, 0x0064_0064, OTHER), Some(100));
        assert_eq!(attribute_decoding(241, SEAGATE), Decoding::Terabytes);
        assert_eq!(attribute_decoding(242, OTHER), Decoding::Terabytes);
        assert_eq!(attribute_decoding(241, SSD), Decoding::Raw);
        // Without a rule, the raw value passes through unchanged.
        for attribute in [3, 195, 220, 231] {
            assert_eq!(attribute_decoding(attribute, SEAGATE), Decoding::Raw);
        }
        assert_eq!(Decoding::Raw.apply(u64::MAX), Some(u64::MAX));
        assert_eq!(bucket(195, 1 << 40, SEAGATE), Some(41));
        // The measures decode their first attribute the same way.
        for kind in [SEAGATE, OTHER, SSD] {
            for m in ALL.iter().filter(|m| m.decode != Decode::Derived) {
                let a = m.attributes[0];
                for raw in [
                    0,
                    28,
                    0x002D_0014_001C,
                    (3 << 32) | 5,
                    12_885_098_499,
                    3_000_000,
                ] {
                    let attribute = attribute_decoding(a, kind).apply(raw);
                    let measure = m.decode(raw, kind);
                    if measure != NONE {
                        assert_eq!(attribute, Some(u64::from(measure)), "{} {raw}", m.name);
                    } else if attribute_decoding(a, kind) != Decoding::Raw {
                        assert_eq!(attribute, None, "{} {raw}", m.name);
                    }
                }
            }
        }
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
