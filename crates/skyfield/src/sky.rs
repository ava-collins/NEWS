//! The page payload: everything the sky looks like from one place at one instant.

use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::Tz;
use serde::Serialize;

use crate::{
    aspects_for, current_hour, day_ruler, moon_phase, planetary_hours, solar_day, to_zodiac,
    AspectEvent, Body, DayLength, Ephemeris, EphemerisError, Moieties, MoonPhase, PlanetaryHour,
    ZodiacPosition, SUPPORTED_FROM, SUPPORTED_UNTIL,
};

/// How far inside the engine's range [`sky_at`] stays, at both ends.
///
/// Derivation. `sky_at` looks up sunrise for the dates either side of the
/// local one, and those searches reach past `at`. It was measured by calling
/// `sky_at` with no validation at 12-hour steps inside each bound, in
/// New_York, Kiritimati and Pago_Pago: at the upper bound 36 hours inside
/// failed and 48 hours inside succeeded, because the following date's sunrise
/// search samples about two days past its own window (the same overshoot the
/// engine documents on `altitude_crossings`); at the lower bound 12 hours
/// failed and 24 succeeded. The failure is also instant-dependent: at the
/// lower bound the previous-date lookup only runs for pre-dawn instants, so a
/// spot check at an afternoon instant can succeed and wrongly suggest the
/// margin is unnecessary.
///
/// The margin is three days, deliberately larger than the measurement. The
/// probe step was 12 hours, so 48 hours is the first tested success, not a
/// proven minimum, and "about two days" set to exactly the tested edge has no
/// slack. Three days out of a 72-year range costs nothing; a contract that
/// silently breaks at the edge costs a wrong status code. Do not tighten this
/// to the measured value.
const MARGIN_DAYS: i64 = 3;

/// First instant [`sky_at`] answers for: [`MARGIN_DAYS`] inside the engine's start.
pub const SKY_SUPPORTED_FROM: DateTime<Utc> = shifted(SUPPORTED_FROM, MARGIN_DAYS);
/// First instant [`sky_at`] refuses at the end: [`MARGIN_DAYS`] inside the engine's end.
pub const SKY_SUPPORTED_UNTIL: DateTime<Utc> = shifted(SUPPORTED_UNTIL, -MARGIN_DAYS);

const fn shifted(bound: DateTime<Utc>, days: i64) -> DateTime<Utc> {
    match DateTime::from_timestamp(bound.timestamp() + days * 86_400, 0) {
        Some(instant) => instant,
        None => panic!("shifted bound is a representable instant"),
    }
}

/// Whether [`sky_at`] can answer for `at`: `[SKY_SUPPORTED_FROM, SKY_SUPPORTED_UNTIL)`.
pub fn sky_is_supported(at: DateTime<Utc>) -> bool {
    (SKY_SUPPORTED_FROM..SKY_SUPPORTED_UNTIL).contains(&at)
}

/// Total width, centred on the instant, of the window aspects are drawn from.
const ASPECT_WINDOW_HOURS: i64 = 24;

/// Where on Earth the sky is being looked at from.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Observer {
    /// Degrees north of the equator.
    pub latitude: f64,
    /// Degrees east of Greenwich.
    pub longitude: f64,
    /// The zone whose calendar decides what "today" is.
    pub timezone: Tz,
}

/// The whole page payload.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sky {
    /// Where the sky was computed for.
    pub observer: Observer,
    /// The instant asked about, on the observer's clock.
    pub local_time: DateTime<Tz>,
    /// Sunrise and sunset for the observer's local date.
    pub day: DayLength,
    /// The Sun's altitude in degrees at the instant.
    pub solar_altitude: f64,
    /// The Moon's phase at the instant.
    pub moon: MoonPhase,
    /// The Moon's zodiac position.
    pub moon_position: ZodiacPosition,
    /// The Sun's zodiac position.
    pub sun_position: ZodiacPosition,
    /// The planet ruling the observer's local date.
    pub day_ruler: Body,
    /// The planetary hour containing the instant, if any.
    pub current_hour: Option<PlanetaryHour>,
    /// Aspects forming or perfecting around the instant.
    pub aspects: Vec<AspectEvent>,
}

/// The sky for `observer` at `at`.
///
/// The supported range is narrower than the engine's by [`MARGIN_DAYS`] at each
/// end: use [`sky_is_supported`], not `is_supported`. Sunrise and sunset are
/// looked up for the dates either side of the local one (the following sunrise
/// bounds the night hours; the previous window serves pre-dawn instants). Those
/// lookups reach about a day out, and the sunrise search then samples about
/// two days beyond its own window; the margin is three days, with slack.
///
/// Without the margin, an instant the engine accepts can make a neighbouring-day
/// lookup leave the engine's range. That leaks an `OutOfRange` carrying the
/// *lookup's* instant, not the caller's (or, at some instants, succeeds). A
/// caller branching on the error would be told about an instant it never asked
/// about. `sky_at` instead returns `OutOfRange(at)` with the caller's instant,
/// which is what a server should branch on.
/// Do not simplify this back to the engine's range.
///
/// # Errors
///
/// [`EphemerisError::OutOfRange`] when `at` is outside [`sky_is_supported`];
/// otherwise propagates the engine's errors.
pub fn sky_at(
    eph: &impl Ephemeris,
    m: &Moieties,
    observer: Observer,
    at: DateTime<Utc>,
) -> Result<Sky, EphemerisError> {
    if !sky_is_supported(at) {
        return Err(EphemerisError::OutOfRange(at));
    }
    let local_time = at.with_timezone(&observer.timezone);
    let local_date = local_time.date_naive();
    let (day, mut hours) = hours_for(eph, &observer, local_date)?;
    // A planetary-hour day runs sunrise to sunrise, so before dawn the instant
    // belongs to the window opened at the previous date's sunrise. If that
    // date was polar it has no hours, and there is honestly no current hour.
    if matches!(day, DayLength::Normal { sunrise, .. } if at < sunrise) {
        let previous = local_date
            .pred_opt()
            .ok_or_else(|| EphemerisError::Backend("date out of calendar range".into()))?;
        hours = hours_for(eph, &observer, previous)?.1;
    }
    let ruler = day_ruler(local_date);

    Ok(Sky {
        local_time,
        day,
        solar_altitude: eph.altitude(Body::Sun, at, observer.latitude, observer.longitude)?,
        moon: moon_phase(eph, at)?,
        moon_position: to_zodiac(eph.longitude(Body::Moon, at)?),
        sun_position: to_zodiac(eph.longitude(Body::Sun, at)?),
        day_ruler: ruler,
        current_hour: current_hour(&hours, at).cloned(),
        aspects: aspects_for(eph, m, at, ASPECT_WINDOW_HOURS)?,
        observer,
    })
}

/// A local date's sunrise and sunset, and its twenty-four planetary hours.
///
/// The nocturnal hours end at the following date's sunrise, which nothing
/// else produces, so it is looked up here. A polar following day has none, and
/// the day then keeps only its twelve diurnal hours.
fn hours_for(
    eph: &impl Ephemeris,
    observer: &Observer,
    local_date: NaiveDate,
) -> Result<(DayLength, Vec<PlanetaryHour>), EphemerisError> {
    let Observer {
        latitude,
        longitude,
        timezone,
    } = observer;
    let day = solar_day(eph, *latitude, *longitude, local_date, timezone)?;
    let following = local_date
        .succ_opt()
        .ok_or_else(|| EphemerisError::Backend("date out of calendar range".into()))?;
    let next_sunrise = match solar_day(eph, *latitude, *longitude, following, timezone)? {
        DayLength::Normal { sunrise, .. } => Some(sunrise),
        DayLength::PolarDay | DayLength::PolarNight => None,
    };
    // `day_ruler` names one of the seven classical planets for every weekday,
    // so the `None` arm is unreachable from here. It is still reported rather
    // than defaulted: a sequence headed by the wrong planet would be a wrong
    // answer with no ephemeris behind it to contradict it, and the page turns
    // this error into a 500 that says so.
    let ruler = day_ruler(local_date);
    let hours = planetary_hours(&day, next_sunrise, ruler).ok_or_else(|| {
        EphemerisError::Backend(format!("{ruler:?} has no place in the Chaldean order"))
    })?;
    Ok((day, hours))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{is_supported, Siderust, Sign};
    use chrono::{Duration, TimeZone};

    /// Twelve, as the alarm's name says. A literal so editing it is deliberate.
    const STALENESS_WARNING_MONTHS: u32 = 12;
    use chrono_tz::America::New_York;

    fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap()
    }

    fn nyc() -> Observer {
        Observer {
            latitude: 40.7128,
            longitude: -74.0060,
            timezone: New_York,
        }
    }

    fn longyearbyen() -> Observer {
        Observer {
            latitude: 78.2232,
            longitude: 15.6267,
            timezone: chrono_tz::Arctic::Longyearbyen,
        }
    }

    #[test]
    fn assembles_a_complete_sky_for_a_known_instant() {
        let sky = sky_at(
            &Siderust,
            &Moieties::embedded(),
            nyc(),
            utc(2026, 11, 12, 17, 35),
        )
        .unwrap();

        assert_eq!(sky.day_ruler, Body::Jupiter);
        assert_eq!(sky.sun_position.sign, Sign::Scorpio);
        assert!(
            sky.solar_altitude > 0.0,
            "the sun is up at 12:35 local in November"
        );
        assert!(sky.current_hour.is_some());
        assert!(!sky.aspects.is_empty(), "the Moon guarantees daily content");
    }

    #[test]
    fn fields_come_from_the_right_questions() {
        let at = utc(2026, 11, 12, 17, 35);
        let m = Moieties::embedded();
        let sky = sky_at(&Siderust, &m, nyc(), at).unwrap();

        // Independent of sky_at's own argument order: a hand-typed oracle.
        let altitude = Siderust.altitude(Body::Sun, at, 40.7128, -74.0060).unwrap();
        assert_eq!(sky.solar_altitude, altitude);
        assert!(
            (28.0..33.0).contains(&altitude),
            "late-autumn noon sun: {altitude}"
        );

        let moon = to_zodiac(Siderust.longitude(Body::Moon, at).unwrap());
        let sun = to_zodiac(Siderust.longitude(Body::Sun, at).unwrap());
        assert_eq!(sky.moon_position, moon);
        assert_eq!(sky.sun_position, sun);
        assert_ne!(sky.moon_position, sky.sun_position);

        // The window is 24 hours total, centred: the same rows as asking directly.
        assert_eq!(sky.aspects, aspects_for(&Siderust, &m, at, 24).unwrap());
    }

    #[test]
    fn serializes_to_json_without_loss() {
        let sky = sky_at(
            &Siderust,
            &Moieties::embedded(),
            nyc(),
            utc(2026, 11, 12, 17, 35),
        )
        .unwrap();
        let json = serde_json::to_string(&sky).unwrap();
        assert!(json.contains("\"day_ruler\""));
    }

    #[test]
    fn produces_a_sky_at_a_polar_latitude() {
        let sky = sky_at(
            &Siderust,
            &Moieties::embedded(),
            longyearbyen(),
            utc(2026, 12, 21, 12, 0),
        )
        .unwrap();
        assert_eq!(sky.day, DayLength::PolarNight);
        assert!(sky.current_hour.is_none());
        assert!(
            !sky.aspects.is_empty(),
            "aspects do not depend on the horizon"
        );
    }

    /// The day's hours tile from its own sunrise to the *next* sunrise.
    fn assert_tiles_sunrise_to_next_sunrise(date: NaiveDate) {
        let (day, hours) = hours_for(&Siderust, &nyc(), date).unwrap();
        let DayLength::Normal { sunrise, sunset } = day else {
            panic!("New York has a normal day");
        };
        let next = solar_day(
            &Siderust,
            40.7128,
            -74.0060,
            date.succ_opt().unwrap(),
            &New_York,
        )
        .unwrap();
        let DayLength::Normal {
            sunrise: next_sunrise,
            ..
        } = next
        else {
            panic!("New York has a normal day");
        };

        assert_eq!(hours.len(), 24);
        assert_eq!(hours[0].start, sunrise);
        assert_eq!(hours[11].end, sunset);
        assert_eq!(hours[23].end, next_sunrise);
        for pair in hours.windows(2) {
            assert_eq!(
                pair[0].end, pair[1].start,
                "gap or overlap at {}",
                pair[1].index
            );
        }
        assert_eq!(
            sunrise.with_timezone(&New_York).date_naive(),
            date,
            "sunrise belongs to the local date asked for"
        );
    }

    fn assert_coherent_on(date: NaiveDate, instants: &[DateTime<Utc>]) {
        assert_tiles_sunrise_to_next_sunrise(date);
        for &at in instants {
            let sky = sky_at(&Siderust, &Moieties::embedded(), nyc(), at).unwrap();
            assert_eq!(sky.local_time.date_naive(), date, "local date at {at}");
            assert_eq!(sky.local_time.with_timezone(&Utc), at);
            assert_eq!(sky.day_ruler, day_ruler(date));
            let hour = sky
                .current_hour
                .unwrap_or_else(|| panic!("no hour at {at}"));
            assert!(
                hour.start <= at && at < hour.end,
                "{at} not inside {hour:?}"
            );
        }
    }

    #[test]
    fn spring_forward_day_is_coherent() {
        // 2026-03-08, clocks jump 02:00 EST -> 03:00 EDT; the local day is 23 hours.
        // 17:00 UTC is 13:00 EDT; 2026-03-09 03:00 UTC is 23:00 EDT, still the 8th
        // locally though already the 9th in UTC.
        assert_coherent_on(
            NaiveDate::from_ymd_opt(2026, 3, 8).unwrap(),
            &[utc(2026, 3, 8, 17, 0), utc(2026, 3, 9, 3, 0)],
        );
    }

    #[test]
    fn fall_back_day_is_coherent() {
        // 2026-11-01, clocks fall 02:00 EDT -> 01:00 EST; the local day is 25 hours.
        // 2026-11-02 03:00 UTC is 22:00 EST, still the 1st locally.
        assert_coherent_on(
            NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(),
            &[utc(2026, 11, 1, 17, 0), utc(2026, 11, 2, 3, 0)],
        );
    }

    #[test]
    fn pre_dawn_instant_has_an_hour_from_the_previous_sunrise() {
        // 02:00 EST on 2026-11-12, about four and a half hours before sunrise.
        let at = utc(2026, 11, 12, 7, 0);
        let sky = sky_at(&Siderust, &Moieties::embedded(), nyc(), at).unwrap();
        let hour = sky.current_hour.expect("a pre-dawn hour");
        assert!(hour.nocturnal);
        assert!(hour.start <= at && at < hour.end);
        assert_eq!(
            sky.local_time.date_naive(),
            NaiveDate::from_ymd_opt(2026, 11, 12).unwrap()
        );
        assert_eq!(sky.day_ruler, Body::Jupiter, "ruler stays calendrical");
        // Seeded by Wednesday (Mercury): Chaldean order from Mercury, not Jupiter.
        let chaldean = [
            Body::Saturn,
            Body::Jupiter,
            Body::Mars,
            Body::Sun,
            Body::Venus,
            Body::Mercury,
            Body::Moon,
        ];
        assert_eq!(hour.ruler, chaldean[(5 + usize::from(hour.index)) % 7]);
    }

    #[test]
    fn pre_dawn_after_polar_night_has_no_hour() {
        // NOT A GUARD. This passes under the naive implementation too: with no
        // previous-window fallback, today's hours start at sunrise, after `at`,
        // so the answer is None either way. Retained as documentation of the
        // polar behaviour only; a fault that removes the polar handling
        // survives it.
        // Longyearbyen 2026-02-15, 02:00 local: the first date with a sunrise
        // after the polar night, so the previous date has no sunrise to open at.
        let at = utc(2026, 2, 15, 1, 0);
        let sky = sky_at(&Siderust, &Moieties::embedded(), longyearbyen(), at).unwrap();
        assert!(
            matches!(sky.day, DayLength::Normal { .. }),
            "today has a sunrise"
        );
        assert!(sky.current_hour.is_none());
    }

    fn range_error(at: DateTime<Utc>) -> Result<Sky, EphemerisError> {
        sky_at(&Siderust, &Moieties::embedded(), nyc(), at)
    }

    #[test]
    fn domain_range_is_inside_the_engines_and_refuses_cleanly() {
        // Deliberately a literal, not `MARGIN_DAYS`: if someone changes the
        // constant, this test must fail so the change is a conscious one.
        let margin = Duration::days(3);
        let second = Duration::seconds(1);
        assert_eq!(SKY_SUPPORTED_FROM, SUPPORTED_FROM + margin);
        assert_eq!(SKY_SUPPORTED_UNTIL, SUPPORTED_UNTIL - margin);

        assert!(range_error(SKY_SUPPORTED_FROM).is_ok());
        assert!(range_error(SKY_SUPPORTED_UNTIL - second).is_ok());
        // The zones where the local date differs most from the UTC one.
        let east = Observer {
            timezone: chrono_tz::Pacific::Kiritimati,
            ..nyc()
        };
        let west = Observer {
            timezone: chrono_tz::Pacific::Pago_Pago,
            ..nyc()
        };
        let m = Moieties::embedded();
        assert!(sky_at(&Siderust, &m, east, SKY_SUPPORTED_UNTIL - second).is_ok());
        assert!(sky_at(&Siderust, &m, west, SKY_SUPPORTED_FROM).is_ok());
        // Outside the domain range but inside the engine's: a clean refusal,
        // carrying the caller's instant. Without validation these succeed or
        // fail depending on the instant (the lower-bound neighbour lookup only
        // runs before dawn), so a single spot check proves nothing.
        for at in [SKY_SUPPORTED_FROM - second, SKY_SUPPORTED_UNTIL] {
            assert!(is_supported(at), "the engine would accept {at}");
            assert!(!sky_is_supported(at));
            assert_eq!(range_error(at).unwrap_err(), EphemerisError::OutOfRange(at));
        }
    }

    /// Whether `now` is inside the warning window before `until`.
    fn within_months_of(now: DateTime<Utc>, until: DateTime<Utc>, months: u32) -> bool {
        now >= until
            .checked_sub_months(chrono::Months::new(months))
            .expect("a representable date")
    }

    /// The alarm's mechanism, on fixed dates so it cannot rot unnoticed.
    #[test]
    fn the_staleness_alarm_fires_at_twelve_months_and_not_before() {
        let until = Utc.with_ymd_and_hms(2033, 8, 29, 0, 0, 0).unwrap();
        let at = |y, m, d| Utc.with_ymd_and_hms(y, m, d, 0, 0, 0).unwrap();
        assert!(!within_months_of(
            at(2032, 8, 28),
            until,
            STALENESS_WARNING_MONTHS
        ));
        assert!(within_months_of(
            at(2032, 8, 29),
            until,
            STALENESS_WARNING_MONTHS
        ));
        assert!(within_months_of(until, until, STALENESS_WARNING_MONTHS));
    }

    /// A deadline alarm, deliberately time-dependent: it passes today and
    /// fails once the calendar closes in on the end of the supported range.
    /// Do not pin the clock to make it deterministic, that removes the point.
    ///
    /// `supported_until_stays_inside_the_backends_delta_t_horizon` catches a
    /// dependency upgrade that moves the backend's horizon, but nothing else
    /// notices the horizon approaching through the mere passage of time. Past
    /// the end of the range the page answers 503 to every visitor.
    #[test]
    fn supported_range_is_not_within_twelve_months_of_ending() {
        let now = Utc::now();
        assert!(
            !within_months_of(now, SKY_SUPPORTED_UNTIL, STALENESS_WARNING_MONTHS),
            "the sky page stops answering at {SKY_SUPPORTED_UNTIL}, less than twelve \
             months from now ({now}). Bump `siderust` to a release with a later ΔT \
             prediction horizon, then advance SUPPORTED_UNTIL in engine.rs and the \
             range in README.md."
        );
    }

    #[test]
    fn night_hour_before_local_midnight_belongs_to_that_days_hours() {
        // Distinguishes a missing next sunrise: with only twelve diurnal hours
        // there is no current hour at 22:00 local.
        let sky = sky_at(
            &Siderust,
            &Moieties::embedded(),
            nyc(),
            utc(2026, 11, 13, 3, 0),
        )
        .unwrap();
        let hour = sky.current_hour.expect("a nocturnal hour");
        assert!(hour.nocturnal);
        assert_eq!(
            sky.day_ruler,
            Body::Jupiter,
            "the 12th local date is a Thursday"
        );
    }
}
