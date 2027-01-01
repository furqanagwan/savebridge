//! Local dates and times as the converter prints them, shown in the user's own format.

use std::{fmt, str::FromStr};

use anyhow::Context;
use serde::Deserialize;
use windows::{
    Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        Globalization::{DATE_SHORTDATE, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS},
        System::Time::FileTimeToSystemTime,
    },
    core::PCWSTR,
};

/// Sorts by time, because the largest unit comes first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "String")]
pub struct LocalTime {
    pub year: u16,
    month: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
}

impl FromStr for LocalTime {
    type Err = anyhow::Error;

    /// Reads `2026-12-31T16:32:43`, with or without the time and what follows it.
    fn from_str(text: &str) -> anyhow::Result<Self> {
        let mut parts = text.split(|c: char| !c.is_ascii_digit()).map_while(|part| part.parse().ok());
        let (year, month, day) = Option::zip(parts.next(), parts.next())
            .zip(parts.next())
            .map(|((year, month), day)| (year, month, day))
            .with_context(|| format!("not a date: {text}"))?;
        let mut time = || parts.next().unwrap_or(0);
        Ok(Self { year, month, day, hour: time(), minute: time(), second: time() })
    }
}

impl TryFrom<String> for LocalTime {
    type Error = anyhow::Error;

    fn try_from(text: String) -> anyhow::Result<Self> {
        text.parse()
    }
}

impl fmt::Display for LocalTime {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let time = SYSTEMTIME {
            wYear: self.year,
            wMonth: self.month,
            wDay: self.day,
            wHour: self.hour,
            wMinute: self.minute,
            ..Default::default()
        };
        let (mut date, mut clock) = ([0; 80], [0; 80]);
        // SAFETY: the pointers are to local values that outlive the calls.
        let (date_length, clock_length) = unsafe {
            (
                GetDateFormatEx(PCWSTR::null(), DATE_SHORTDATE, Some(&time), PCWSTR::null(), Some(&mut date), PCWSTR::null()),
                GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(&time), PCWSTR::null(), Some(&mut clock)),
            )
        };
        let text = |buffer: &[u16], length: i32| String::from_utf16_lossy(&buffer[..(length - 1).max(0) as usize]);
        write!(f, "{} {}", text(&date, date_length), text(&clock, clock_length))
    }
}

/// The year of a Unix time, for a game's release date.
pub fn year_of(unix: i64) -> Option<u16> {
    let ticks = u64::try_from(unix.checked_add(11_644_473_600)?).ok()?.checked_mul(10_000_000)?;
    let file_time = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut time = SYSTEMTIME::default();
    // SAFETY: both pointers are to local values.
    unsafe { FileTimeToSystemTime(&file_time, &mut time) }.ok()?;
    Some(time.wYear)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_converter_prints() {
        let time: LocalTime = "2026-12-31T16:32:43.123456".parse().unwrap();
        assert_eq!((time.year, time.month, time.day, time.hour, time.minute, time.second), (2026, 12, 31, 16, 32, 43));
        assert_eq!("2026-12-31".parse::<LocalTime>().unwrap().hour, 0);
        assert!("soon".parse::<LocalTime>().is_err());
        assert!(time > "2026-12-31T16:32:42".parse().unwrap());
        assert!(time.to_string().contains("32"), "{time}");
    }

    #[test]
    fn release_years() {
        assert_eq!(year_of(1_364_256_000), Some(2013));
        assert_eq!(year_of(i64::MIN), None);
    }
}
