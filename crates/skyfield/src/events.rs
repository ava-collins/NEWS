//! Solar and lunar events for an observer: sunrise and sunset, and the Moon's
//! phase.
//!
//! Everything here reaches the engine through the [`Ephemeris`] trait and
//! nothing else.
//!
//! # Phase names
//!
//! The eight [`PhaseName`]s divide the Sun-Moon elongation into eight equal
//! 45-degree bands **centred** on the principal phases: New Moon at 0 degrees,
//! First Quarter at 90, Full at 180, Last Quarter at 270. So New spans
//! elongations within 22.5 degrees of the Sun, the quarters within 22.5 degrees
//! of a right angle, Full within 22.5 degrees of opposition, and the crescent
//! and gibbous names fill the bands between. The elongation is recovered from
//! the illuminated fraction (`k = (1 - cos e) / 2`) and the waxing flag.

use chrono::{DateTime, Duration, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use serde::Serialize;

use crate::bodies::Body;
use crate::engine::{Ephemeris, EphemerisError, SUPPORTED_UNTIL};

/// Altitude of the Sun's centre at sunrise and sunset: the Sun's semi-diameter
/// plus standard atmospheric refraction at the horizon.
const SUNRISE_ALTITUDE_DEGREES: f64 = -0.833;

/// Crossings closer than this are one crossing reported twice. The engine
/// refines roots to microseconds, so a genuine pair this close would be a Sun
/// barely grazing the threshold.
const DUPLICATE_TOLERANCE: Duration = Duration::seconds(30);

/// How far either side of a crossing to sample altitude when deciding whether
/// it is a rise or a set.
const DIRECTION_PROBE: Duration = Duration::minutes(1);

/// `altitude_crossings` samples about two days past the end of its window, and
/// the engine refuses instants near [`SUPPORTED_UNTIL`]. Widened windows stay
/// this far inside it.
const END_MARGIN: Duration = Duration::days(4);

/// How a local calendar day looks from the Sun's point of view.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub enum DayLength {
    /// The Sun rises and sets.
    Normal {
        /// When the Sun's centre rises through -0.833 degrees.
        sunrise: DateTime<Utc>,
        /// The following moment it falls back through it.
        sunset: DateTime<Utc>,
    },
    /// The Sun stays above the horizon (no sunset that day).
    PolarDay,
    /// The Sun stays below the horizon (no sunrise that day).
    PolarNight,
}

/// Sunrise and sunset for `local_date` at the observer.
///
/// `lon` is east-positive degrees. Zero crossings in the day is not an error:
/// the Sun's altitude at local mid-day says whether it was up all day
/// ([`DayLength::PolarDay`]) or down all day ([`DayLength::PolarNight`]).
///
/// Sunrise is a rising crossing and sunset the falling crossing that follows
/// it. When the local day clips one of the pair (a sunset just after midnight,
/// or a sunrise at 23:50) the search is widened by a day either side to find
/// the partner, which may therefore lie outside `local_date`. If even the
/// widened search finds no partner, the day has a rise without a set (or the
/// reverse) because the Sun is crossing into or out of a polar regime; it is
/// then reported as polar day or night by its mid-day altitude.
///
/// # Errors
///
/// Propagates [`EphemerisError`] from the engine.
pub fn solar_day(
    eph: &impl Ephemeris,
    lat: f64,
    lon: f64,
    local_date: NaiveDate,
    tz: &Tz,
) -> Result<DayLength, EphemerisError> {
    let start = local_midnight(local_date, tz)?;
    let end = local_midnight(
        local_date
            .succ_opt()
            .ok_or_else(|| EphemerisError::Backend("date out of calendar range".into()))?,
        tz,
    )?;

    let in_day = directed_crossings(eph, lat, lon, start, end)?;
    let first_rise = in_day.iter().find(|c| c.rising);
    if let Some(rise) = first_rise {
        if let Some(set) = in_day.iter().find(|c| !c.rising && c.at > rise.at) {
            return Ok(DayLength::Normal {
                sunrise: rise.at,
                sunset: set.at,
            });
        }
    }

    if !in_day.is_empty() {
        // The day clips one half of the pair: widen to find the partner.
        let wide_from = start - Duration::days(1);
        let wide_to = (end + Duration::days(1))
            .min(SUPPORTED_UNTIL - END_MARGIN)
            .max(end);
        let wide = directed_crossings(eph, lat, lon, wide_from, wide_to)?;
        if let Some(rise) = first_rise {
            if let Some(set) = wide.iter().find(|c| !c.rising && c.at > rise.at) {
                return Ok(DayLength::Normal {
                    sunrise: rise.at,
                    sunset: set.at,
                });
            }
        } else if let Some(set) = in_day.iter().find(|c| !c.rising) {
            if let Some(rise) = wide.iter().rev().find(|c| c.rising && c.at < set.at) {
                return Ok(DayLength::Normal {
                    sunrise: rise.at,
                    sunset: set.at,
                });
            }
        }
    }

    // No complete rise-and-set: classify by where the Sun is mid-day.
    let noon = start + (end - start) / 2;
    let altitude = eph.altitude(Body::Sun, noon, lat, lon)?;
    Ok(if altitude > SUNRISE_ALTITUDE_DEGREES {
        DayLength::PolarDay
    } else {
        DayLength::PolarNight
    })
}

struct Crossing {
    at: DateTime<Utc>,
    rising: bool,
}

/// The Sun's horizon crossings in `[from, to)`, deduplicated and labelled
/// rising or falling.
fn directed_crossings(
    eph: &impl Ephemeris,
    lat: f64,
    lon: f64,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<Vec<Crossing>, EphemerisError> {
    let raw = eph.altitude_crossings(Body::Sun, from, to, lat, lon, SUNRISE_ALTITUDE_DEGREES)?;
    let mut crossings: Vec<Crossing> = Vec::with_capacity(raw.len());
    let mut sorted = raw;
    sorted.sort_unstable();
    for at in sorted {
        if let Some(previous) = crossings.last() {
            if at - previous.at < DUPLICATE_TOLERANCE {
                continue;
            }
        }
        let before = eph.altitude(Body::Sun, at - DIRECTION_PROBE, lat, lon)?;
        let after = eph.altitude(Body::Sun, at + DIRECTION_PROBE, lat, lon)?;
        crossings.push(Crossing {
            at,
            rising: after > before,
        });
    }
    Ok(crossings)
}

/// The UTC instant of local midnight at the start of `date`. When a DST
/// transition removes midnight itself, the first instant that exists.
fn local_midnight(date: NaiveDate, tz: &Tz) -> Result<DateTime<Utc>, EphemerisError> {
    for hour in 0..4 {
        let time = NaiveTime::from_hms_opt(hour, 0, 0).expect("valid time");
        if let Some(at) = tz.from_local_datetime(&date.and_time(time)).earliest() {
            return Ok(at.with_timezone(&Utc));
        }
    }
    Err(EphemerisError::Backend(format!(
        "no local midnight for {date} in {tz}"
    )))
}

/// The Moon's phase, in eight bands. See the module documentation for where
/// the boundaries fall.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum PhaseName {
    /// Elongation within 22.5 degrees of the Sun.
    New,
    /// Waxing, 22.5 to 67.5 degrees.
    WaxingCrescent,
    /// Waxing, 67.5 to 112.5 degrees.
    FirstQuarter,
    /// Waxing, 112.5 to 157.5 degrees.
    WaxingGibbous,
    /// Within 22.5 degrees of opposition.
    Full,
    /// Waning, 157.5 to 112.5 degrees.
    WaningGibbous,
    /// Waning, 112.5 to 67.5 degrees.
    LastQuarter,
    /// Waning, 67.5 to 22.5 degrees.
    WaningCrescent,
}

/// The Moon's illumination and phase at an instant.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct MoonPhase {
    /// Illuminated fraction of the disc, `[0, 1]` (not a percentage).
    pub illumination: f64,
    /// The named phase.
    pub phase_name: PhaseName,
    /// Whether the illuminated fraction is growing.
    pub waxing: bool,
}

/// How far ahead to look when deciding whether the Moon is waxing. The Moon
/// gains about half a degree an hour on the Sun, ample against rounding.
const WAXING_STEP: Duration = Duration::hours(1);

/// Angular separation of Moon and Sun along the ecliptic, `[0, 180]`.
fn separation(eph: &impl Ephemeris, at: DateTime<Utc>) -> Result<f64, EphemerisError> {
    let moon = eph.position(Body::Moon, at)?.longitude;
    let sun = eph.position(Body::Sun, at)?.longitude;
    let difference = (moon - sun).rem_euclid(360.0);
    Ok(if difference > 180.0 {
        360.0 - difference
    } else {
        difference
    })
}

/// Phase of the Moon at `at`.
///
/// The Moon is waxing while its separation from the Sun is growing, so the
/// separation is compared at `at` and an hour later (an hour earlier in the
/// final hour of the supported range, where a later instant is refused).
///
/// # Errors
///
/// Propagates [`EphemerisError`] from the engine.
pub fn moon_phase(eph: &impl Ephemeris, at: DateTime<Utc>) -> Result<MoonPhase, EphemerisError> {
    let illumination = eph.moon_illumination(at)?;
    let waxing = if at + WAXING_STEP < SUPPORTED_UNTIL {
        separation(eph, at + WAXING_STEP)? > separation(eph, at)?
    } else {
        separation(eph, at)? > separation(eph, at - WAXING_STEP)?
    };
    Ok(MoonPhase {
        illumination,
        phase_name: name_phase(illumination, waxing),
        waxing,
    })
}

fn name_phase(illumination: f64, waxing: bool) -> PhaseName {
    // k = (1 - cos e) / 2, so e = acos(1 - 2k).
    let elongation = (1.0 - 2.0 * illumination.clamp(0.0, 1.0))
        .acos()
        .to_degrees();
    match (elongation, waxing) {
        (e, _) if e < 22.5 => PhaseName::New,
        (e, _) if e >= 157.5 => PhaseName::Full,
        (e, true) if e < 67.5 => PhaseName::WaxingCrescent,
        (e, true) if e < 112.5 => PhaseName::FirstQuarter,
        (_, true) => PhaseName::WaxingGibbous,
        (e, false) if e < 67.5 => PhaseName::WaningCrescent,
        (e, false) if e < 112.5 => PhaseName::LastQuarter,
        (_, false) => PhaseName::WaningGibbous,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_bands_are_centred_on_the_principal_phases() {
        let k = |e: f64| (1.0 - e.to_radians().cos()) / 2.0;
        assert_eq!(name_phase(k(10.0), true), PhaseName::New);
        assert_eq!(name_phase(k(45.0), true), PhaseName::WaxingCrescent);
        assert_eq!(name_phase(k(90.0), true), PhaseName::FirstQuarter);
        assert_eq!(name_phase(k(135.0), true), PhaseName::WaxingGibbous);
        assert_eq!(name_phase(k(175.0), false), PhaseName::Full);
        assert_eq!(name_phase(k(135.0), false), PhaseName::WaningGibbous);
        assert_eq!(name_phase(k(90.0), false), PhaseName::LastQuarter);
        assert_eq!(name_phase(k(45.0), false), PhaseName::WaningCrescent);
    }
}
