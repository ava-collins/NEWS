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
/// polar days and nights. A normal day with no `next_sunrise` (the following
/// day is polar) yields only its twelve diurnal hours.
///
/// `None` when `day_ruler` is not one of the seven classical planets. The
/// Chaldean sequence starts at the day's ruler and there is no place in it for
/// Uranus, Neptune or Pluto, so there is no sequence to return. This is public
/// and takes any [`Body`], and it used to answer by falling back to the head
/// of the order — Saturn — which is a wrong answer, in the one module with no
/// ephemeris standing behind it to contradict one.
pub fn planetary_hours(
    day: &DayLength,
    next_sunrise: Option<DateTime<Utc>>,
    day_ruler: Body,
) -> Option<Vec<PlanetaryHour>> {
    let first = CHALDEAN.iter().position(|b| *b == day_ruler)?;
    let DayLength::Normal { sunrise, sunset } = day else {
        return Some(Vec::new());
    };
    // Every boundary is computed once from a UTC span and shared by the hour
    // ending and the hour beginning there, so tiling holds by construction.
    // Without a next sunrise only the daylight hours are determined.
    let mut boundaries: Vec<DateTime<Utc>> =
        (0..=12).map(|i| split(*sunrise, *sunset, i)).collect();
    if let Some(next_sunrise) = next_sunrise {
        boundaries.extend((1..=12).map(|i| split(*sunset, next_sunrise, i)));
    }
    Some(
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
            .collect(),
    )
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

    /// [`planetary_hours`] for a ruler that has hours, which every caller in
    /// this module uses on purpose; the `None` case has its own test.
    fn hours_of(
        day: &DayLength,
        next_sunrise: Option<DateTime<Utc>>,
        ruler: Body,
    ) -> Vec<PlanetaryHour> {
        planetary_hours(day, next_sunrise, ruler).expect("a classical ruler")
    }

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

    /// Roughly ten hours of daylight and fourteen of dark.
    fn short_winter_day() -> DayLength {
        DayLength::Normal {
            sunrise: utc(2026, 11, 12, 11, 30),
            sunset: utc(2026, 11, 12, 21, 30),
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
        let hours = hours_of(&normal_day(), Some(next_sunrise()), Body::Jupiter);
        assert_eq!(hours[0].ruler, Body::Jupiter);
        assert_eq!(hours.len(), 24);
    }

    #[test]
    fn hours_follow_chaldean_order() {
        let hours = hours_of(&normal_day(), Some(next_sunrise()), Body::Jupiter);
        let got: Vec<_> = hours[..4].iter().map(|h| h.ruler).collect();
        assert_eq!(got, vec![Body::Jupiter, Body::Mars, Body::Sun, Body::Venus]);
    }

    #[test]
    fn hours_tile_the_day_without_gaps_or_overlaps() {
        // Not a DST test: this function takes UTC instants, so a local-time
        // transition cannot reach it. That is the point of the UTC-internal
        // design. Real DST coverage belongs in Task 6, where a local date is
        // converted to UTC.
        let hours = hours_of(&normal_day(), Some(next_sunrise()), Body::Jupiter);
        for pair in hours.windows(2) {
            assert_eq!(pair[0].end, pair[1].start, "gap or overlap between hours");
        }
        assert_eq!(hours.len(), 24);
    }

    #[test]
    fn a_normal_day_without_a_next_sunrise_still_yields_its_daylight_hours() {
        // Task 6 passes None when the following day is polar. The twelve
        // diurnal hours are fully determined by this day's own sunrise and
        // sunset, so discarding them would lose real information.
        let hours = hours_of(&normal_day(), None, Body::Jupiter);
        assert_eq!(hours.len(), 12);
        assert!(hours.iter().all(|h| !h.nocturnal));
    }

    #[test]
    fn polar_day_yields_no_planetary_hours() {
        assert!(hours_of(&DayLength::PolarDay, None, Body::Sun).is_empty());
        assert!(hours_of(&DayLength::PolarNight, None, Body::Sun).is_empty());
    }

    #[test]
    fn diurnal_and_nocturnal_hours_have_different_lengths() {
        // ~10h of daylight and ~14h of dark give ~50-minute and ~70-minute
        // hours. An implementation splitting the whole 24 hours evenly would
        // pass every other test in this module.
        let hours = hours_of(&short_winter_day(), Some(next_sunrise()), Body::Jupiter);
        let diurnal = hours[0].end - hours[0].start;
        let nocturnal = hours[12].end - hours[12].start;
        assert!(!hours[0].nocturnal && hours[12].nocturnal);
        assert!(
            (nocturnal - diurnal).num_minutes().abs() > 10,
            "expected markedly unequal hours, got {diurnal} and {nocturnal}"
        );
        assert_eq!(hours[12].start, utc(2026, 11, 12, 21, 30));
        assert_eq!(hours[23].end, next_sunrise());
    }

    #[test]
    fn rulers_run_through_sunset_and_land_on_the_next_weekday() {
        // Thursday's 25th hour would be Friday's first: Venus.
        let hours = hours_of(&normal_day(), Some(next_sunrise()), Body::Jupiter);
        assert_eq!(hours[12].ruler, CHALDEAN[(1 + 12) % 7]);
        assert_eq!(CHALDEAN[(1 + 24) % 7], day_ruler(date(2026, 11, 13)));
    }

    #[test]
    fn a_body_outside_the_chaldean_order_has_no_hours_rather_than_saturns() {
        // Unreachable from `day_ruler`, which only names the seven. But this
        // is public and takes any `Body`, and the old fallback to index 0
        // answered "Saturn's sequence" for the three modern planets: a wrong
        // answer with nothing in the module able to notice.
        for body in [Body::Uranus, Body::Neptune, Body::Pluto] {
            assert_eq!(
                planetary_hours(&normal_day(), Some(next_sunrise()), body),
                None,
                "{body:?} has no place in the Chaldean order"
            );
            // Nor by way of the polar early return, which comes second.
            assert_eq!(planetary_hours(&DayLength::PolarDay, None, body), None);
        }
        // And each of the seven still yields a full day, headed by itself.
        for ruler in CHALDEAN {
            let hours = hours_of(&normal_day(), Some(next_sunrise()), ruler);
            assert_eq!(hours.len(), 24, "{ruler:?}");
            assert_eq!(hours[0].ruler, ruler);
        }
    }

    #[test]
    fn current_hour_is_start_inclusive_end_exclusive() {
        let hours = hours_of(&normal_day(), Some(next_sunrise()), Body::Jupiter);
        assert_eq!(current_hour(&hours, hours[3].start).unwrap().index, 3);
        assert_eq!(current_hour(&hours, hours[3].end).unwrap().index, 4);
        assert!(current_hour(&hours, hours[0].start - Duration::seconds(1)).is_none());
        assert!(current_hour(&hours, next_sunrise()).is_none());
    }
}
