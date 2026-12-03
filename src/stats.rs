//! Adding up the days: per model and pooled (hard disks, SSDs), drive days and failures per measure range, and
//! what failed drives showed before they failed.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::dates;
use crate::day::{ATTRIBUTE_SLOTS, Day, Row};
use crate::measures::{self, Decoding, Group, MAX_RANGES, N, NONE};
use crate::model;

/// How long before a failure the values it is compared with are from: at least this many days.
pub const HISTORY_DAYS: i64 = 30;
const NO_DAY: i64 = i64::MIN;

/// The groups whose signs are looked for before a failure.
pub const SIGNS: [Group; 3] = [Group::Media, Group::Interface, Group::Mechanical];

/// One range of one measure.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Cell {
    /// Days drives spent in the range.
    pub drive_days: u64,
    /// Failures of drives in the range on the day they failed.
    pub failures: u64,
    /// Drives that were in the range at least once.
    pub drives: u64,
}

/// What failed drives showed.
#[derive(Clone, Default, Debug)]
pub struct Before {
    pub failures: u64,
    /// No media, interface or mechanical values at all on the last day.
    pub no_smart: u64,
    /// Above zero on the last day, per group of [`SIGNS`].
    pub present: [u64; 3],
    /// None of the groups above zero.
    pub present_none: u64,
    /// Failures with values from at least [`HISTORY_DAYS`] before to compare with.
    pub with_history: u64,
    /// Risen since then, per group of [`SIGNS`].
    pub rose: [u64; 3],
    pub rose_none: u64,
}

#[derive(Clone, Debug)]
pub struct Stats {
    pub drives: u64,
    pub drive_days: u64,
    pub failures: u64,
    pub first_day: i64,
    pub last_day: i64,
    /// Per measure, per range.
    pub measures: Vec<[Cell; MAX_RANGES]>,
    pub before: Before,
}

impl Default for Stats {
    fn default() -> Self {
        Self {
            drives: 0,
            drive_days: 0,
            failures: 0,
            first_day: i64::MAX,
            last_day: i64::MIN,
            measures: vec![[Cell::default(); MAX_RANGES]; N],
            before: Before::default(),
        }
    }
}

pub struct ModelInfo {
    pub key: String,
    /// The names it is written as in the data.
    pub names: BTreeSet<String>,
    pub ssd: bool,
    /// Drives per capacity in bytes.
    pub capacities: BTreeMap<u64, u64>,
    pub stats: Stats,
    /// Drive days whose power-on hours were left out.
    pub implausible_hours: u64,
    /// Per attribute: how its raw values were decoded, and [drive days, failures] per raw and normalized bucket
    /// (see [`crate::day`]).
    pub attributes: BTreeMap<u8, Attribute>,
    /// Per year the drives went into service ([`UNKNOWN_YEAR`]: no power-on hours when first seen).
    pub cohorts: BTreeMap<i64, Cohort>,
}

/// Drives that went into service in the same year.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Cohort {
    pub drives: u64,
    pub drive_days: u64,
    pub failures: u64,
}

pub const UNKNOWN_YEAR: i64 = 0;

/// One attribute of a model.
#[derive(Clone, Debug)]
pub struct Attribute {
    pub decoding: Decoding,
    /// [drive days, failures] per raw and normalized bucket.
    pub counts: Vec<[u64; 2]>,
}

/// The year a drive went into service: the day it is first seen, less its power-on hours.
fn service_year(day: i64, hours: u32) -> i64 {
    if hours == NONE {
        return UNKNOWN_YEAR;
    }
    dates::civil_from_days(day - i64::from(hours) / 24).0
}

struct Drive {
    model: u32,
    failed: bool,
    cohort: i64,
    first_day: i64,
    /// Its power-on hours were implausible once: they are left out from then on.
    bad_hours: bool,
    /// Per measure, a bit per range the drive has been in.
    seen: [u16; N],
    last: [u32; N],
    last_day: i64,
    mid: [u32; N],
    mid_day: i64,
    old: [u32; N],
    old_day: i64,
}

impl Drive {
    fn new(model: u32, day: i64) -> Self {
        Self {
            model,
            failed: false,
            cohort: UNKNOWN_YEAR,
            first_day: day,
            bad_hours: false,
            seen: [0; N],
            last: [NONE; N],
            last_day: NO_DAY,
            mid: [NONE; N],
            mid_day: NO_DAY,
            old: [NONE; N],
            old_day: NO_DAY,
        }
    }

    /// Keeps values from at least [`HISTORY_DAYS`] ago: `mid` is renewed from the last day once it is that old,
    /// and the one it replaces becomes `old`.
    fn age_snapshots(&mut self, day: i64) {
        if self.last_day == NO_DAY {
            return;
        }
        if self.mid_day == NO_DAY {
            self.mid = self.last;
            self.mid_day = self.last_day;
        } else if day - self.mid_day >= HISTORY_DAYS {
            self.old = self.mid;
            self.old_day = self.mid_day;
            self.mid = self.last;
            self.mid_day = self.last_day;
        }
    }

    /// The newest values from at least [`HISTORY_DAYS`] before `day`.
    fn history(&self, day: i64) -> Option<&[u32; N]> {
        if self.mid_day != NO_DAY && day - self.mid_day >= HISTORY_DAYS {
            Some(&self.mid)
        } else if self.old_day != NO_DAY {
            Some(&self.old)
        } else {
            None
        }
    }
}

/// What a failed drive showed, for [`Before`].
struct Signs {
    smart: bool,
    present: [bool; 3],
    rose: Option<[bool; 3]>,
}

impl Signs {
    fn of(values: &[u32; N], history: Option<&[u32; N]>) -> Self {
        let in_group = |g: Group| measures::ALL.iter().map(move |m| m.group == g);
        let smart = SIGNS
            .iter()
            .any(|&g| in_group(g).zip(values).any(|(yes, &v)| yes && v != NONE));
        let present = SIGNS.map(|g| {
            in_group(g)
                .zip(values)
                .any(|(yes, &v)| yes && v != NONE && v > 0)
        });
        let rose = history.map(|then| {
            SIGNS.map(|g| {
                in_group(g)
                    .zip(values.iter().zip(then))
                    .any(|(yes, (&now, &was))| yes && now != NONE && was != NONE && now > was)
            })
        });
        Self {
            smart,
            present,
            rose,
        }
    }

    fn add_to(&self, before: &mut Before) {
        before.failures += 1;
        if !self.smart {
            before.no_smart += 1;
            return;
        }
        for (count, &yes) in before.present.iter_mut().zip(&self.present) {
            *count += u64::from(yes);
        }
        before.present_none += u64::from(!self.present.contains(&true));
        if let Some(rose) = self.rose {
            before.with_history += 1;
            for (count, &yes) in before.rose.iter_mut().zip(&rose) {
                *count += u64::from(yes);
            }
            before.rose_none += u64::from(!rose.contains(&true));
        }
    }
}

#[derive(Default)]
pub struct Aggregate {
    pub models: Vec<ModelInfo>,
    keys: HashMap<String, u32>,
    /// Hard disks, then SSDs.
    pub pooled: [Stats; 2],
    drives: HashMap<Box<str>, Drive>,
    days: HashSet<i64>,
    /// Rows of drives after the day they failed.
    pub after_failure: u64,
    /// Power-on hours left out: fewer than the drive had been in the data.
    pub implausible_hours: u64,
}

impl Aggregate {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The number of days added.
    #[must_use]
    pub fn days(&self) -> usize {
        self.days.len()
    }

    fn model_id(&mut self, name: &str) -> u32 {
        let key = model::key(name);
        let id = *self.keys.entry(key.clone()).or_insert_with(|| {
            self.models.push(ModelInfo {
                key,
                names: BTreeSet::new(),
                ssd: model::ssd(name),
                capacities: BTreeMap::new(),
                stats: Stats::default(),
                implausible_hours: 0,
                attributes: BTreeMap::new(),
                cohorts: BTreeMap::new(),
            });
            u32::try_from(self.models.len() - 1).unwrap_or(u32::MAX)
        });
        if let Some(info) = self.models.get_mut(id as usize) {
            info.names.insert(name.to_owned());
        }
        id
    }

    /// Adds a day's attribute counts to its models'.
    fn merge_attributes(&mut self, ids: &[u32], day: &Day) {
        for ((&id, counts), &kind) in ids.iter().zip(&day.counts).zip(&day.kinds) {
            let Some(info) = self.models.get_mut(id as usize) else {
                continue;
            };
            for (&attribute, slots) in day
                .attributes
                .iter()
                .zip(counts.as_chunks::<ATTRIBUTE_SLOTS>().0.iter())
            {
                if slots.iter().all(|c| c[0] == 0) {
                    continue;
                }
                let total = info
                    .attributes
                    .entry(attribute)
                    .or_insert_with(|| Attribute {
                        decoding: measures::attribute_decoding(attribute, kind),
                        counts: vec![[0; 2]; ATTRIBUTE_SLOTS],
                    });
                for (t, c) in total.counts.iter_mut().zip(slots) {
                    t[0] += u64::from(c[0]);
                    t[1] += u64::from(c[1]);
                }
            }
        }
    }

    /// Adds a day; days must come in order. A day seen before (in another archive) is skipped: false.
    pub fn add(&mut self, day: Day) -> bool {
        if !self.days.insert(day.day) {
            return false;
        }
        let ids: Vec<u32> = day.models.iter().map(|n| self.model_id(n)).collect();
        self.merge_attributes(&ids, &day);
        let Self {
            models,
            pooled,
            drives,
            after_failure,
            implausible_hours,
            ..
        } = self;
        for mut row in day.rows {
            let Some(&model) = ids.get(row.model as usize) else {
                continue;
            };
            let Some(info) = models.get_mut(model as usize) else {
                continue;
            };
            let mut new = false;
            let drive = match drives.entry(row.serial.clone()) {
                Entry::Occupied(e) => {
                    let d = e.into_mut();
                    if d.model != model {
                        *d = Drive::new(model, day.day);
                        new = true;
                    }
                    d
                }
                Entry::Vacant(e) => {
                    new = true;
                    e.insert(Drive::new(model, day.day))
                }
            };
            if drive.failed {
                *after_failure += 1;
                continue;
            }
            let Some(pool) = pooled.get_mut(usize::from(info.ssd)) else {
                continue;
            };
            if new {
                *info.capacities.entry(row.capacity).or_default() += 1;
                let hours = row
                    .values
                    .get(measures::POWER_ON_HOURS)
                    .copied()
                    .unwrap_or(NONE);
                drive.cohort = service_year(day.day, hours);
            }
            let cohort = info.cohorts.entry(drive.cohort).or_default();
            cohort.drives += u64::from(new);
            cohort.drive_days += 1;
            cohort.failures += u64::from(row.failure);
            let hours = row
                .values
                .get(measures::POWER_ON_HOURS)
                .copied()
                .unwrap_or(NONE);
            if hours != NONE
                && (drive.bad_hours || !plausible_hours(hours, day.day - drive.first_day))
            {
                for i in [measures::POWER_ON_HOURS, measures::WORKLOAD] {
                    if let Some(v) = row.values.get_mut(i) {
                        *v = NONE;
                    }
                }
                drive.bad_hours = true;
                *implausible_hours += 1;
                info.implausible_hours += 1;
            }
            drive.age_snapshots(day.day);
            let signs = row
                .failure
                .then(|| Signs::of(&row.values, drive.history(day.day)));
            for stats in [&mut info.stats, pool] {
                record(stats, &row, day.day, new, &drive.seen, signs.as_ref());
            }
            for ((seen, &value), m) in drive.seen.iter_mut().zip(&row.values).zip(measures::ALL) {
                if value != NONE {
                    *seen |= 1 << m.range(value);
                }
            }
            drive.last = row.values;
            drive.last_day = day.day;
            drive.failed = row.failure;
        }
        true
    }

    /// Every drive's last values: (model, failed, values).
    pub fn last_values(&self) -> impl Iterator<Item = (u32, bool, &[u32; N])> {
        self.drives.values().map(|d| (d.model, d.failed, &d.last))
    }
}

/// Whether a drive that has been in the data for `days` can have this many power-on hours (some firmware reports
/// hours since a reset, or in another unit). A day of slack, and the drive may have been off a tenth of the time.
fn plausible_hours(hours: u32, days: i64) -> bool {
    i64::from(hours) + 24 >= days * 24 * 9 / 10
}

fn record(
    stats: &mut Stats,
    row: &Row,
    day: i64,
    new: bool,
    seen: &[u16; N],
    signs: Option<&Signs>,
) {
    stats.drives += u64::from(new);
    stats.drive_days += 1;
    stats.first_day = stats.first_day.min(day);
    stats.last_day = stats.last_day.max(day);
    for (((cells, &value), m), &seen) in stats
        .measures
        .iter_mut()
        .zip(&row.values)
        .zip(measures::ALL)
        .zip(seen)
    {
        if value == NONE {
            continue;
        }
        let range = m.range(value);
        if let Some(cell) = cells.get_mut(range) {
            cell.drive_days += 1;
            cell.failures += u64::from(row.failure);
            cell.drives += u64::from(seen & (1 << range) == 0);
        }
    }
    if let Some(signs) = signs {
        stats.failures += 1;
        signs.add_to(&mut stats.before);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(name: &str) -> usize {
        measures::ALL.iter().position(|m| m.name == name).unwrap()
    }

    fn row(serial: &str, failure: bool, pending: u32, crc: u32) -> Row {
        let mut values = [NONE; N];
        values[index("pending_sectors")] = pending;
        values[index("crc_errors")] = crc;
        Row {
            serial: serial.into(),
            model: 0,
            failure,
            capacity: 1000,
            values,
        }
    }

    fn day(day: i64, rows: Vec<Row>) -> Day {
        Day {
            attributes: vec![5],
            counts: vec![{
                let mut c = vec![[0; 2]; ATTRIBUTE_SLOTS];
                c[0] = [u32::try_from(rows.len()).unwrap(), 0];
                c
            }],
            day,
            models: vec!["WDC TESTMODEL1".into()],
            kinds: vec![measures::Kind::default()],
            rows,
        }
    }

    #[test]
    fn counts_days_ranges_and_failures() {
        let mut agg = Aggregate::new();
        for d in 0..40 {
            let mut rows = vec![row("TEST0001", false, 0, 0)];
            if d < 39 {
                // Pending sectors from day 20, failed on day 38; a row after the failure is ignored.
                rows.push(row("TEST0002", d == 38, if d >= 20 { 9 } else { 0 }, 2));
            }
            assert!(agg.add(day(d, rows)));
        }
        assert!(!agg.add(day(5, vec![])));
        assert_eq!(agg.after_failure, 0);
        let info = &agg.models[0];
        assert_eq!(info.key, "TESTMODEL1");
        assert_eq!(info.capacities.get(&1000), Some(&2));
        let s = &info.stats;
        assert_eq!((s.drives, s.drive_days, s.failures), (2, 40 + 39, 1));
        let pending = &s.measures[index("pending_sectors")];
        assert_eq!(
            pending[0],
            Cell {
                drive_days: 40 + 20,
                failures: 0,
                drives: 2
            }
        );
        assert_eq!(
            pending[2],
            Cell {
                drive_days: 19,
                failures: 1,
                drives: 1
            }
        );
        // The failure: pending sectors and CRC errors present; compared with day 0..8, the pending sectors rose,
        // the CRC errors didn't.
        let b = &s.before;
        assert_eq!((b.failures, b.no_smart, b.with_history), (1, 0, 1));
        assert_eq!(b.present, [1, 1, 0]);
        assert_eq!(b.rose, [1, 0, 0]);
        assert_eq!((b.present_none, b.rose_none), (0, 0));
        assert_eq!(agg.pooled[0].drive_days, 79);
        // Attribute counts add up over the days.
        assert_eq!(info.attributes[&5].counts[0], [79, 0]);
        assert_eq!(info.attributes[&5].decoding, Decoding::Low32);
        // No power-on hours: the service year is unknown.
        assert_eq!(
            info.cohorts[&UNKNOWN_YEAR],
            Cohort {
                drives: 2,
                drive_days: 79,
                failures: 1
            }
        );
        assert_eq!(agg.pooled[1].drive_days, 0);
    }

    #[test]
    fn hours_lower_than_the_time_in_the_data() {
        assert!(plausible_hours(1000, 30));
        assert!(plausible_hours(0, 1));
        assert!(!plausible_hours(986, 365));
        let mut agg = Aggregate::new();
        let poh = index("power_on_hours");
        for (d, hours) in [(0, 900), (100, 986), (101, 3300), (102, 3324)] {
            let mut r = row("TEST0004", false, 0, 0);
            r.values[poh] = hours;
            agg.add(day(d, vec![r]));
        }
        // Once implausible, a drive's hours are left out for good.
        assert_eq!(agg.implausible_hours, 3);
        assert_eq!(agg.models[0].implausible_hours, 3);
        let cells = &agg.models[0].stats.measures[poh];
        assert_eq!(cells[0].drive_days, 1);
    }

    #[test]
    fn cohorts_by_service_year() {
        let poh = index("power_on_hours");
        let mut agg = Aggregate::new();
        let first = dates::parse("2020-03-01").unwrap();
        // Two years in service when first seen, and new.
        for (serial, hours) in [("TEST0005", 2 * 8766), ("TEST0006", 10)] {
            let mut r = row(serial, false, 0, 0);
            r.values[poh] = hours;
            agg.add(day(first + i64::from(hours == 10), vec![r]));
        }
        let cohorts = &agg.models[0].cohorts;
        assert_eq!(cohorts.keys().copied().collect::<Vec<_>>(), [2018, 2020]);
        assert_eq!(cohorts[&2018].drives, 1);
    }

    #[test]
    fn rows_after_a_failure_and_no_smart() {
        let mut agg = Aggregate::new();
        agg.add(day(0, vec![row("TEST0003", true, NONE, NONE)]));
        agg.add(day(1, vec![row("TEST0003", false, 0, 0)]));
        assert_eq!(agg.after_failure, 1);
        let b = &agg.models[0].stats.before;
        assert_eq!((b.failures, b.no_smart, b.with_history), (1, 1, 0));
    }
}
