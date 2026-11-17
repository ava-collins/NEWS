//! Solar and lunar events for an observer: sunrise and sunset, and the Moon's
//! phase.
//!
//! Everything here reaches the engine through the [`Ephemeris`] trait and
//! nothing else.
//!
//! # Phase names
//!
//! The four principal phases (New, First Quarter, Full, Last Quarter) name an
//! instant, so each gets a narrow band: [`PRINCIPAL_HALF_WIDTH_DEGREES`] either
//! side of 0, 90, 180 and 270 degrees of elongation. The crescent and gibbous
//! names cover everything between, so a Moon 34% lit is a waxing crescent and
//! never a "first quarter", which a reader takes to be half lit. The elongation
//! is recovered from the illuminated fraction (`k = (1 - cos e) / 2`) and the
//! waxing flag.

use chrono::{DateTime, Duration, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use serde::Serialize;

use crate::bodies::Body;
use crate::engine::{Ephemeris, EphemerisError, SUPPORTED_FROM, SUPPORTED_UNTIL};

/// Altitude of the Sun's centre at sunrise and sunset: the Sun's semi-diameter
/// plus standard atmospheric refraction at the horizon. Shared with the
/// palette, so the page's daylight colours and the sunrise time agree.
pub const SUNRISE_ALTITUDE_DEGREES: f64 = -0.833;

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
        let wide_from = (start - Duration::days(1)).max(SUPPORTED_FROM);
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
    //
    // Why the clock midpoint is safe, recorded here so it is not re-litigated.
    // The midpoint of local midnight to local midnight is solar noon only
    // where the zone matches its meridian, so the obvious worry is a zone
    // offset far enough to sample the wrong half of the day. It cannot
    // mislead, for two reasons together.
    //
    // First, this line is reached only when there is no complete rise-and-set
    // pair even after widening by a day either side. With zero crossings in
    // the whole widened window the Sun's state is uniform across it, and any
    // instant inside gives the same answer; the midpoint is then merely
    // convenient. With a split pair the day is one entering or leaving a
    // polar regime, and those converge: the last day before polar night has
    // its only above-horizon stretch around solar noon, and the last day
    // before polar day its only below-horizon stretch around solar midnight.
    // So the midpoint has to be wrong by about twelve hours to land on the
    // wrong side.
    //
    // Second, no zone is anywhere near that. The largest standing offset from
    // a zone's own meridian is about three hours; twelve would be a zone on
    // the far side of the planet from its clock. Three hours of slack against
    // a twelve-hour margin is not delicate.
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
    /// Elongation within the principal half-width of the Sun.
    New,
    /// Waxing, up to the First Quarter band.
    WaxingCrescent,
    /// Waxing, within the principal half-width of 90 degrees.
    FirstQuarter,
    /// Waxing, between First Quarter and Full.
    WaxingGibbous,
    /// Within the principal half-width of opposition.
    Full,
    /// Waning, between Full and Last Quarter.
    WaningGibbous,
    /// Waning, within the principal half-width of 90 degrees.
    LastQuarter,
    /// Waning, between Last Quarter and New.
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

/// Phase of the Moon at `at`.
///
/// The Moon is waxing while its elongation (ecliptic longitude east of the Sun)
/// is in `[0, 180)`: 0 to 180 degrees runs from new to full, 180 to 360 from
/// full back to new. This is exact at every instant, with no second sample and
/// no fold at conjunction or opposition to reverse the answer.
///
/// # Errors
///
/// Propagates [`EphemerisError`] from the engine.
pub fn moon_phase(eph: &impl Ephemeris, at: DateTime<Utc>) -> Result<MoonPhase, EphemerisError> {
    let illumination = eph.moon_illumination(at)?;
    let moon = eph.position(Body::Moon, at)?.longitude;
    let sun = eph.position(Body::Sun, at)?.longitude;
    let waxing = (moon - sun).rem_euclid(360.0) < 180.0;
    Ok(MoonPhase {
        illumination,
        phase_name: name_phase(illumination, waxing),
        waxing,
    })
}

/// How far from a principal phase's exact elongation its name still applies.
pub const PRINCIPAL_HALF_WIDTH_DEGREES: f64 = 5.0;

fn name_phase(illumination: f64, waxing: bool) -> PhaseName {
    // k = (1 - cos e) / 2, so e = acos(1 - 2k).
    let elongation = (1.0 - 2.0 * illumination.clamp(0.0, 1.0))
        .acos()
        .to_degrees();
    let w = PRINCIPAL_HALF_WIDTH_DEGREES;
    match (elongation, waxing) {
        (e, _) if e < w => PhaseName::New,
        (e, _) if e >= 180.0 - w => PhaseName::Full,
        (e, true) if e < 90.0 - w => PhaseName::WaxingCrescent,
        (e, true) if e < 90.0 + w => PhaseName::FirstQuarter,
        (_, true) => PhaseName::WaxingGibbous,
        (e, false) if e < 90.0 - w => PhaseName::WaningCrescent,
        (e, false) if e < 90.0 + w => PhaseName::LastQuarter,
        (_, false) => PhaseName::WaningGibbous,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(e: f64) -> f64 {
        (1.0 - e.to_radians().cos()) / 2.0
    }

    #[test]
    fn principal_phases_are_narrow_and_the_names_between_fill_the_gaps() {
        assert_eq!(name_phase(k(3.0), true), PhaseName::New);
        assert_eq!(name_phase(k(45.0), true), PhaseName::WaxingCrescent);
        assert_eq!(name_phase(k(90.0), true), PhaseName::FirstQuarter);
        assert_eq!(name_phase(k(135.0), true), PhaseName::WaxingGibbous);
        assert_eq!(name_phase(k(178.0), false), PhaseName::Full);
        assert_eq!(name_phase(k(135.0), false), PhaseName::WaningGibbous);
        assert_eq!(name_phase(k(90.0), false), PhaseName::LastQuarter);
        assert_eq!(name_phase(k(45.0), false), PhaseName::WaningCrescent);
    }

    #[test]
    fn a_name_never_contradicts_the_illumination_beside_it() {
        // 70.78 degrees of elongation is 33.6% lit: a crescent, not a quarter.
        assert_eq!(name_phase(0.336, true), PhaseName::WaxingCrescent);
        assert_eq!(name_phase(0.336, false), PhaseName::WaningCrescent);
        for tenth in 0..=1800 {
            let e = f64::from(tenth) / 10.0;
            for waxing in [true, false] {
                let lit = k(e);
                match name_phase(lit, waxing) {
                    PhaseName::FirstQuarter | PhaseName::LastQuarter => {
                        assert!((0.45..=0.55).contains(&lit), "{lit} at {e}")
                    }
                    PhaseName::WaxingCrescent | PhaseName::WaningCrescent => {
                        assert!(lit < 0.5, "{lit} at {e}")
                    }
                    PhaseName::WaxingGibbous | PhaseName::WaningGibbous => {
                        assert!(lit > 0.5, "{lit} at {e}")
                    }
                    PhaseName::New => assert!(lit < 0.01, "{lit} at {e}"),
                    PhaseName::Full => assert!(lit > 0.99, "{lit} at {e}"),
                }
            }
        }
    }
}
