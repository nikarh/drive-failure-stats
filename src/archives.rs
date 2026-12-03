//! Backblaze's archives: a zip a year for 2013-2015, then one a quarter.

use std::fmt;

use crate::dates;

/// Where the archives are, as Backblaze's Drive Stats page links them.
pub const BASE_URL: &str = "https://f001.backblazeb2.com/file/Backblaze-Hard-Drive-Data/";

/// One archive: a year (`quarter` 0, until 2015) or a quarter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Archive {
    pub year: i64,
    pub quarter: i64,
}

impl Archive {
    /// `data_2015` or `data_Q3_2026`.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        let rest = name.strip_prefix("data_")?;
        let rest = rest.strip_suffix(".zip").unwrap_or(rest);
        let archive = if let Some(q) = rest.strip_prefix('Q') {
            let (q, y) = q.split_once('_')?;
            Self {
                year: y.parse().ok()?,
                quarter: q.parse().ok()?,
            }
        } else {
            Self {
                year: rest.parse().ok()?,
                quarter: 0,
            }
        };
        let valid = match archive.quarter {
            0 => (2013..=2015).contains(&archive.year),
            1..=4 => archive.year >= 2016,
            _ => false,
        };
        valid.then_some(archive)
    }

    #[must_use]
    pub fn file_name(self) -> String {
        format!("{self}.zip")
    }

    #[must_use]
    pub fn url(self) -> String {
        format!("{BASE_URL}{}", self.file_name())
    }

    /// The quarter before this one (or the year before, for the yearly ones).
    #[must_use]
    pub fn previous(self) -> Self {
        match (self.year, self.quarter) {
            (y, 0 | 1) if y <= 2016 => Self {
                year: y - 1,
                quarter: 0,
            },
            (y, 1) => Self {
                year: y - 1,
                quarter: 4,
            },
            (y, q) => Self {
                year: y,
                quarter: q - 1,
            },
        }
    }
}

impl fmt::Display for Archive {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.quarter {
            0 => write!(f, "data_{}", self.year),
            q => write!(f, "data_Q{q}_{}", self.year),
        }
    }
}

/// The quarter a day is in.
#[must_use]
pub fn quarter_of(day: i64) -> Archive {
    let (year, month, _) = dates::civil_from_days(day);
    Archive {
        year,
        quarter: (month - 1) / 3 + 1,
    }
}

/// Every archive up to and including `last`, oldest first.
#[must_use]
pub fn until(last: Archive) -> Vec<Archive> {
    let mut all: Vec<Archive> = (2013..=2015)
        .map(|year| Archive { year, quarter: 0 })
        .collect();
    for year in 2016..=last.year {
        for quarter in 1..=4 {
            let a = Archive { year, quarter };
            if a <= last {
                all.push(a);
            }
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        let a = Archive::parse("data_Q3_2026.zip").unwrap();
        assert_eq!(
            a,
            Archive {
                year: 2026,
                quarter: 3
            }
        );
        assert_eq!(a.to_string(), "data_Q3_2026");
        assert_eq!(
            Archive::parse("data_2014").unwrap().file_name(),
            "data_2014.zip"
        );
        assert_eq!(Archive::parse("data_2016"), None);
        assert_eq!(Archive::parse("data_Q5_2020"), None);
        assert_eq!(Archive::parse("data_Q1_2015"), None);
    }

    #[test]
    fn order() {
        let all = until(Archive {
            year: 2017,
            quarter: 2,
        });
        let names: Vec<String> = all.iter().map(ToString::to_string).collect();
        assert_eq!(
            names,
            [
                "data_2013",
                "data_2014",
                "data_2015",
                "data_Q1_2016",
                "data_Q2_2016",
                "data_Q3_2016",
                "data_Q4_2016",
                "data_Q1_2017",
                "data_Q2_2017"
            ]
        );
        assert!(all.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(
            Archive {
                year: 2016,
                quarter: 1
            }
            .previous()
            .to_string(),
            "data_2015"
        );
        assert_eq!(
            Archive {
                year: 2020,
                quarter: 1
            }
            .previous()
            .to_string(),
            "data_Q4_2019"
        );
        assert_eq!(
            quarter_of(dates::parse("2026-12-03").unwrap()).to_string(),
            "data_Q4_2026"
        );
    }
}
