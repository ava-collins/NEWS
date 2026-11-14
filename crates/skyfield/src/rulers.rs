//! Planetary day and hour rulers.
//!
//! Everything here is plain date and time arithmetic: no ephemeris is
//! consulted. The caller supplies the sunrise, sunset and next sunrise.

use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc, Weekday};
use serde::Serialize;

use crate::bodies::Body;
use crate::events::DayLength;

/// The hour rulers in Chaldean order, slowest planet first, cycling.
const CHALDEAN: [Body; 7] = [
    Body::Saturn,
    Body::Jupiter,
    Body::Mars,
    Body::Sun,
    Body::Venus,
    Body::Mercury,
    Body::Moon,
];

/// One of the twenty-four planetary hours of a day.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlanetaryHour {
    /// The planet ruling this hour.
    pub ruler: Body,
    /// Position within the day, 0 to 23.
    pub index: u8,
    /// When the hour begins.
    pub start: DateTime<Utc>,
    /// When the hour ends; the next hour's start.
    pub end: DateTime<Utc>,
    /// True for the twelve hours between sunset and the next sunrise.
    pub nocturnal: bool,
}

/// The planet ruling a local calendar day.
///
/// Takes the local date: the day turns over at local midnight, not at
/// sunrise, so that it never disagrees with the date shown beside it.
pub fn day_ruler(local_date: NaiveDate) -> Body {
    match local_date.weekday() {
        Weekday::Sun => Body::Sun,
        Weekday::Mon => Body::Moon,
        Weekday::Tue => Body::Mars,
        Weekday::Wed => Body::Mercury,
        Weekday::Thu => Body::Jupiter,
        Weekday::Fri => Body::Venus,
        Weekday::Sat => Body::Saturn,
    }
}

/// The twenty-four planetary hours of a day: twelve equal parts of
/// sunrise to sunset, then twelve equal parts of sunset to `next_sunrise`.
///
/// The day and night hours differ in length, which is the point. Empty for
/// polar days and nights, and when a normal day has no `next_sunrise`.
pub fn planetary_hours(
    day: &DayLength,
    next_sunrise: Option<DateTime<Utc>>,
    day_ruler: Body,
) -> Vec<PlanetaryHour> {
    let (DayLength::Normal { sunrise, sunset }, Some(next_sunrise)) = (day, next_sunrise) else {
        return Vec::new();
    };
    // Every boundary is computed once from a UTC span and shared by the hour
    // ending and the hour beginning there, so tiling holds by construction.
    let boundaries: Vec<DateTime<Utc>> = (0..=12)
        .map(|i| split(*sunrise, *sunset, i))
        .chain((1..=12).map(|i| split(*sunset, next_sunrise, i)))
        .collect();
    let first = CHALDEAN.iter().position(|b| *b == day_ruler).unwrap_or(0);
    boundaries
        .windows(2)
        .enumerate()
        .map(|(i, w)| PlanetaryHour {
            ruler: CHALDEAN[(first + i) % 7],
            index: i as u8,
            start: w[0],
            end: w[1],
            nocturnal: i >= 12,
        })
        .collect()
}

/// `from + (to - from) * i / 12`, exact at both ends.
fn split(from: DateTime<Utc>, to: DateTime<Utc>, i: i64) -> DateTime<Utc> {
    let nanos = (to - from).num_nanoseconds().unwrap_or(i64::MAX);
    from + Duration::nanoseconds((i128::from(nanos) * i128::from(i) / 12) as i64)
}

/// The hour containing `at`, start inclusive and end exclusive.
pub fn current_hour(hours: &[PlanetaryHour], at: DateTime<Utc>) -> Option<&PlanetaryHour> {
    hours.iter().find(|h| h.start <= at && at < h.end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap()
    }

    /// New York, 2026-11-12: sunrise 06:30 EST, sunset 16:45 EST.
    fn normal_day() -> DayLength {
        DayLength::Normal {
            sunrise: utc(2026, 11, 12, 11, 30),
            sunset: utc(2026, 11, 12, 21, 45),
        }
    }

    fn next_sunrise() -> DateTime<Utc> {
        utc(2026, 11, 13, 11, 31)
    }

    /// New York, 2026-03-08, the US spring-forward day. The local day is 23
    /// hours long (05:00Z to 04:00Z next day); sunrise and sunset are UTC instants.
    fn spring_forward_day() -> DayLength {
        DayLength::Normal {
            sunrise: utc(2026, 3, 8, 11, 7),
            sunset: utc(2026, 3, 8, 22, 48),
        }
    }

    #[test]
    fn thursday_is_ruled_by_jupiter() {
        assert_eq!(day_ruler(date(2026, 11, 12)), Body::Jupiter);
    }

    #[test]
    fn day_ruler_follows_the_calendar_week() {
        assert_eq!(day_ruler(date(2026, 11, 9)), Body::Moon);
        assert_eq!(day_ruler(date(2026, 11, 15)), Body::Sun);
    }

    #[test]
    fn first_hour_of_the_day_is_ruled_by_the_day_ruler() {
        let hours = planetary_hours(&normal_day(), Some(next_sunrise()), Body::Jupiter);
        assert_eq!(hours[0].ruler, Body::Jupiter);
        assert_eq!(hours.len(), 24);
    }

    #[test]
    fn hours_follow_chaldean_order() {
        let hours = planetary_hours(&normal_day(), Some(next_sunrise()), Body::Jupiter);
        let got: Vec<_> = hours[..4].iter().map(|h| h.ruler).collect();
        assert_eq!(got, vec![Body::Jupiter, Body::Mars, Body::Sun, Body::Venus]);
    }

    #[test]
    fn hours_tile_the_day_without_gaps_across_a_dst_transition() {
        let hours = planetary_hours(
            &spring_forward_day(),
            Some(utc(2026, 3, 9, 11, 5)),
            day_ruler(date(2026, 3, 8)),
        );
        for pair in hours.windows(2) {
            assert_eq!(pair[0].end, pair[1].start, "gap or overlap between hours");
        }
        assert_eq!(hours.len(), 24);
    }

    #[test]
    fn polar_day_yields_no_planetary_hours() {
        assert!(planetary_hours(&DayLength::PolarDay, None, Body::Sun).is_empty());
        assert!(planetary_hours(&DayLength::PolarNight, None, Body::Sun).is_empty());
    }

    #[test]
    fn day_and_night_hours_differ_in_length() {
        let hours = planetary_hours(&normal_day(), Some(next_sunrise()), Body::Jupiter);
        let day = hours[0].end - hours[0].start;
        let night = hours[12].end - hours[12].start;
        assert!(night > day + Duration::minutes(10));
        assert!(!hours[11].nocturnal && hours[12].nocturnal);
        assert_eq!(hours[0].start, utc(2026, 11, 12, 11, 30));
        assert_eq!(hours[12].start, utc(2026, 11, 12, 21, 45));
        assert_eq!(hours[23].end, next_sunrise());
    }

    #[test]
    fn rulers_run_through_sunset_and_land_on_the_next_weekday() {
        // Thursday's 25th hour would be Friday's first: Venus.
        let hours = planetary_hours(&normal_day(), Some(next_sunrise()), Body::Jupiter);
        assert_eq!(hours[12].ruler, CHALDEAN[(1 + 12) % 7]);
        assert_eq!(CHALDEAN[(1 + 24) % 7], day_ruler(date(2026, 11, 13)));
    }

    #[test]
    fn current_hour_is_start_inclusive_end_exclusive() {
        let hours = planetary_hours(&normal_day(), Some(next_sunrise()), Body::Jupiter);
        assert_eq!(current_hour(&hours, hours[3].start).unwrap().index, 3);
        assert_eq!(current_hour(&hours, hours[3].end).unwrap().index, 4);
        assert!(current_hour(&hours, hours[0].start - Duration::seconds(1)).is_none());
        assert!(current_hour(&hours, next_sunrise()).is_none());
    }
}
