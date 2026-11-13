//! The `siderust`-backed implementation of [`Ephemeris`].
//!
//! Three things the backend does not do for us, and this module therefore does
//! explicitly:
//!
//! 1. **Geocentric conversion.** `vsop87e` returns *barycentric* rectangular
//!    coordinates; the Meeus/Williams Pluto series returns *heliocentric* ones.
//!    Both are reduced to the Earth's centre by computing the Earth's own
//!    barycentric vector at the same instant and subtracting. Only the Moon's
//!    ELP2000-82B path is geocentric to begin with. The spec is explicit that
//!    this matters most for the Moon, where the difference between geocentric
//!    and topocentric reaches about a degree.
//! 2. **Light time.** A body is seen where it was when the light left it. The
//!    delay is iterated once: take the geometric distance, step back
//!    `distance / c`, and re-evaluate.
//! 3. **Frame.** VSOP87 and ELP2000 both deliver the IAU 2006 mean ecliptic of
//!    J2000. The tropical zodiac is referred to the *true* equinox and ecliptic
//!    *of date*, so annual aberration is applied on the mean equator of J2000
//!    and the result is then rotated by the IAU 2006/2000B precession-nutation
//!    matrix and the true obliquity.
//!
//! Gravitational light deflection is not applied. Its largest value is 1.75
//! arcseconds at the solar limb and it falls below 0.1 arcseconds more than a
//! degree from the Sun, which is inside every tolerance the accuracy suite
//! asserts.

use chrono::{DateTime, Utc};

use siderust::astro::{aberration, precession};
use siderust::bodies::solar_system;
use siderust::coordinates::cartesian::Position;
use siderust::coordinates::centers::{Geocentric, Geodetic, ReferenceCenter};
use siderust::coordinates::frames::{EclipticMeanJ2000, EquatorialMeanJ2000, ECEF, ICRS};
use siderust::coordinates::transform::TransformFrame;
use siderust::ephemeris::{pluto, Vsop87Ephemeris};
use siderust::event::altitude::{crossings, AltitudeProvider, SearchOpts};
use siderust::event::horizontal;
use siderust::event::lunar::phase::moon_phase_geocentric;
use siderust::qtty::{AstronomicalUnit, Days, Degree, Degrees, Meters, Radian, Radians};
use siderust::time::{Interval, JulianDate, ModifiedJulianDate, Time, JD, MJD, TT, UTC};

use crate::bodies::Body;
use crate::engine::{EclipticPosition, Ephemeris, EphemerisError};

/// Speed of light in astronomical units per day, from the IAU 2009 system of
/// constants: `86400 s * 299 792.458 km/s / 149 597 870.7 km`.
const C_AU_PER_DAY: f64 = 173.144_632_674_240_5;

/// Half the interval the longitude rate is differenced over, in days.
const SPEED_HALF_STEP_DAYS: f64 = 0.5;

/// The `siderust` ephemeris: VSOP87 for the planets, ELP2000-82B for the Moon,
/// and the Meeus/Williams series for Pluto.
#[derive(Debug, Clone, Copy, Default)]
pub struct Siderust;

impl Ephemeris for Siderust {
    fn position(&self, body: Body, at: DateTime<Utc>) -> Result<EclipticPosition, EphemerisError> {
        let jd = julian_date_tt(at)?;
        let (longitude, latitude, distance_au) = apparent_ecliptic_of_date(body, jd);

        // Central difference over a day. A one-sided difference would bias the
        // rate by half the acceleration over the step, which is enough to put
        // the sign wrong for a body within hours of its station.
        let step = Days::new(SPEED_HALF_STEP_DAYS);
        let before = apparent_ecliptic_of_date(body, jd - step).0;
        let after = apparent_ecliptic_of_date(body, jd + step).0;
        let longitude_speed = signed_degrees(after - before) / (2.0 * SPEED_HALF_STEP_DAYS);

        Ok(EclipticPosition {
            longitude,
            latitude,
            distance_au,
            longitude_speed,
        })
    }

    fn altitude(
        &self,
        body: Body,
        at: DateTime<Utc>,
        lat: f64,
        lon: f64,
    ) -> Result<f64, EphemerisError> {
        let mjd = modified_julian_date_tt(at)?;
        let altitude = altitude_provider(body).altitude_at(&site(lat, lon), mjd);
        Ok(altitude.to::<Degree>().value())
    }

    fn altitude_crossings(
        &self,
        body: Body,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        lat: f64,
        lon: f64,
        threshold_degrees: f64,
    ) -> Result<Vec<DateTime<Utc>>, EphemerisError> {
        if to <= from {
            return Ok(Vec::new());
        }
        let window = Interval::new(modified_julian_date_tt(from)?, modified_julian_date_tt(to)?);

        let events = crossings(
            altitude_provider(body),
            &site(lat, lon),
            window,
            Degrees::new(threshold_degrees),
            SearchOpts::default(),
        );

        let mut instants = Vec::with_capacity(events.len());
        for event in events {
            let at = utc_from_modified_julian_date_tt(event.mjd)?;
            // The window is half-open, and the search can land on `to` itself
            // when a crossing sits within its time tolerance of the end.
            if at >= from && at < to {
                instants.push(at);
            }
        }
        instants.sort_unstable();
        Ok(instants)
    }

    fn moon_illumination(&self, at: DateTime<Utc>) -> Result<f64, EphemerisError> {
        let jd = julian_date_tt(at)?;
        let geometry = moon_phase_geocentric::<Vsop87Ephemeris>(jd);
        Ok(geometry.illuminated_fraction.value())
    }
}

// ---------------------------------------------------------------------------
// Positions
// ---------------------------------------------------------------------------

/// Apparent geocentric ecliptic longitude and latitude in degrees, and the
/// light-time-corrected distance in AU, referred to the true equinox and
/// ecliptic of date.
fn apparent_ecliptic_of_date(body: Body, jd: JulianDate) -> (f64, f64, f64) {
    // The delay comes from the geometric distance; one iteration suffices,
    // because the correction to the delay is the body's radial motion over the
    // delay itself, which moves the direction by well under a milliarcsecond
    // for every body here.
    let geometric = geocentric_ecliptic_j2000(body, jd, jd);
    let delay = Days::new(norm(geometric) / C_AU_PER_DAY);
    let retarded = geocentric_ecliptic_j2000(body, jd - delay, jd);
    let distance_au = norm(retarded);

    // Annual aberration is defined on the mean equator and equinox of J2000
    // and uses the Earth's barycentric velocity, which the backend supplies.
    let ecliptic = Position::<Geocentric, EclipticMeanJ2000, AstronomicalUnit>::new(
        retarded[0],
        retarded[1],
        retarded[2],
    );
    let equatorial: Position<Geocentric, EquatorialMeanJ2000, AstronomicalUnit> =
        ecliptic.to_frame();
    let aberrated = aberration::apply_aberration(equatorial, jd);

    // `gcrs_to_true_ecliptic_of_date_matrix` takes an ICRS/GCRS vector, so the
    // J2000 frame bias comes off first. It then applies IAU 2006 precession,
    // IAU 2000B nutation, and the true obliquity in one rotation.
    let icrs: Position<Geocentric, ICRS, AstronomicalUnit> = aberrated.to_frame();
    let apparent = precession::gcrs_to_true_ecliptic_of_date_matrix(jd).apply_array([
        icrs.x().value(),
        icrs.y().value(),
        icrs.z().value(),
    ]);

    // `rem_euclid` can return exactly 360.0 for a vanishingly small negative
    // input, and the contract on `EclipticPosition::longitude` is a half-open
    // [0, 360). A later task divides longitude by 30 to pick a zodiac sign, so
    // 360.0 would index one sign past the twelfth.
    let wrapped = apparent[1]
        .atan2(apparent[0])
        .to_degrees()
        .rem_euclid(360.0);
    let longitude = if wrapped >= 360.0 { 0.0 } else { wrapped };
    let latitude = (apparent[2] / norm(apparent))
        .clamp(-1.0, 1.0)
        .asin()
        .to_degrees();
    (longitude, latitude, distance_au)
}

/// Geometric position of `body` relative to the Earth's centre, in the IAU
/// 2006 mean ecliptic of J2000 and in AU, with the body sampled at `jd_body`
/// and the Earth at `jd_earth`.
///
/// Passing a retarded `jd_body` with the observing `jd_earth` is what applies
/// light time: the photon left the body at `jd_body` and reaches the Earth's
/// centre at `jd_earth`.
fn geocentric_ecliptic_j2000(body: Body, jd_body: JulianDate, jd_earth: JulianDate) -> [f64; 3] {
    let body_position = barycentric_ecliptic_j2000(body, jd_body);
    let earth_position = to_au(solar_system::Earth::vsop87e(jd_earth));
    [
        body_position[0] - earth_position[0],
        body_position[1] - earth_position[1],
        body_position[2] - earth_position[2],
    ]
}

/// Barycentric position of `body` in the IAU 2006 mean ecliptic of J2000, AU.
fn barycentric_ecliptic_j2000(body: Body, jd: JulianDate) -> [f64; 3] {
    match body {
        Body::Sun => to_au(solar_system::Sun::vsop87e(jd)),
        Body::Mercury => to_au(solar_system::Mercury::vsop87e(jd)),
        Body::Venus => to_au(solar_system::Venus::vsop87e(jd)),
        Body::Mars => to_au(solar_system::Mars::vsop87e(jd)),
        Body::Jupiter => to_au(solar_system::Jupiter::vsop87e(jd)),
        Body::Saturn => to_au(solar_system::Saturn::vsop87e(jd)),
        Body::Uranus => to_au(solar_system::Uranus::vsop87e(jd)),
        Body::Neptune => to_au(solar_system::Neptune::vsop87e(jd)),
        // ELP2000-82B is geocentric, so the Earth's own barycentric vector is
        // added to bring the Moon onto the same origin as everything else.
        Body::Moon => {
            let earth = to_au(solar_system::Earth::vsop87e(jd));
            let moon = to_au(solar_system::Moon::get_geo_position::<AstronomicalUnit>(jd));
            [earth[0] + moon[0], earth[1] + moon[1], earth[2] + moon[2]]
        }
        // The Meeus/Williams series is heliocentric, so the Sun's barycentric
        // offset is added for the same reason.
        Body::Pluto => {
            let sun = to_au(solar_system::Sun::vsop87e(jd));
            let pluto = to_au(pluto::Pluto::get_heliocentric(jd));
            [sun[0] + pluto[0], sun[1] + pluto[1], sun[2] + pluto[2]]
        }
    }
}

fn to_au<C: ReferenceCenter>(
    position: Position<C, EclipticMeanJ2000, AstronomicalUnit>,
) -> [f64; 3] {
    [
        position.x().value(),
        position.y().value(),
        position.z().value(),
    ]
}

fn norm(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// Reduce a difference of angles in degrees to `(-180, 180]`, so that a body
/// crossing 0 degrees does not read as a 360-degree jump.
fn signed_degrees(degrees: f64) -> f64 {
    let wrapped = degrees.rem_euclid(360.0);
    if wrapped > 180.0 {
        wrapped - 360.0
    } else {
        wrapped
    }
}

// ---------------------------------------------------------------------------
// Altitude
// ---------------------------------------------------------------------------

fn site(lat: f64, lon: f64) -> Geodetic<ECEF> {
    // East-positive longitude, and sea level: the spec's altitude thresholds
    // are geometric and carry no observer elevation.
    Geodetic::<ECEF>::new(Degrees::new(lon), Degrees::new(lat), Meters::new(0.0))
}

/// `siderust`'s altitude engine for `body`.
///
/// It ships providers for the Sun, the Moon and Mercury through Neptune, each
/// with its own scan-step tuning. Pluto has none, so [`PlutoAltitude`] below
/// supplies one by the same route `siderust` uses for the planets.
fn altitude_provider(body: Body) -> &'static dyn AltitudeProvider {
    match body {
        Body::Sun => &solar_system::Sun,
        Body::Moon => &solar_system::Moon,
        Body::Mercury => &solar_system::Mercury,
        Body::Venus => &solar_system::Venus,
        Body::Mars => &solar_system::Mars,
        Body::Jupiter => &solar_system::Jupiter,
        Body::Saturn => &solar_system::Saturn,
        Body::Uranus => &solar_system::Uranus,
        Body::Neptune => &solar_system::Neptune,
        Body::Pluto => &PlutoAltitude,
    }
}

/// Topocentric altitude of Pluto, which `siderust` does not provide.
///
/// This follows `siderust`'s own route for the planets exactly: a geometric
/// geocentric J2000 vector handed to `geocentric_j2000_to_apparent_topocentric`,
/// which applies diurnal parallax, precession and nutation, and then to the
/// horizontal transform. Light time and aberration are deliberately not applied
/// here, for the same reason they are not on that path: together they shift a
/// direction by about 20 arcseconds, which moves a rise or set time by a second
/// or two, and the altitude thresholds this feeds are not read that finely. The
/// position reported by [`Ephemeris::position`] does apply both.
struct PlutoAltitude;

impl AltitudeProvider for PlutoAltitude {
    fn altitude_at(&self, observer: &Geodetic<ECEF>, mjd: ModifiedJulianDate) -> Radians {
        let jd: JulianDate = mjd.to::<JD>();
        let geocentric = geocentric_ecliptic_j2000(Body::Pluto, jd, jd);
        let ecliptic = Position::<Geocentric, EclipticMeanJ2000, AstronomicalUnit>::new(
            geocentric[0],
            geocentric[1],
            geocentric[2],
        );
        let equatorial: Position<Geocentric, EquatorialMeanJ2000, AstronomicalUnit> =
            ecliptic.to_frame();
        let topocentric =
            horizontal::geocentric_j2000_to_apparent_topocentric(&equatorial, *observer, jd);
        horizontal::equatorial_to_horizontal(&topocentric, *observer, jd)
            .alt()
            .to::<Radian>()
    }

    fn scan_step_hint(&self) -> Option<Days> {
        // Pluto rises and sets once a day like anything else, so the planets'
        // two-hour scan step is the right granularity.
        Some(Days::new(2.0 / 24.0))
    }
}

// ---------------------------------------------------------------------------
// Time
// ---------------------------------------------------------------------------

/// TT Julian Date for a UTC instant. The backend's series are all argued in
/// TT, and conflating it with UTC would misplace fast bodies by the Moon's
/// motion over a minute or so.
fn julian_date_tt(at: DateTime<Utc>) -> Result<JulianDate, EphemerisError> {
    utc_time(at).map(|t| t.to::<TT>().to::<JD>())
}

fn modified_julian_date_tt(at: DateTime<Utc>) -> Result<ModifiedJulianDate, EphemerisError> {
    utc_time(at).map(|t| t.to::<TT>().to::<MJD>())
}

fn utc_time(at: DateTime<Utc>) -> Result<Time<UTC, siderust::time::J2000s>, EphemerisError> {
    // The only failure here is a civil instant the leap-second history cannot
    // label, which is a coverage question about the instant.
    Time::<UTC>::try_from_chrono(at).map_err(|_| EphemerisError::OutOfRange(at))
}

fn utc_from_modified_julian_date_tt(
    mjd: ModifiedJulianDate,
) -> Result<DateTime<Utc>, EphemerisError> {
    mjd.to::<UTC>()
        .try_to_chrono()
        .map_err(|e| EphemerisError::Backend(format!("MJD {} has no UTC label: {e}", mjd.value())))
}

#[cfg(test)]
mod tests {
    use chrono::{NaiveDate, TimeZone};

    use super::*;

    fn utc(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
        Utc.from_utc_datetime(
            &NaiveDate::from_ymd_opt(year, month, day)
                .expect("valid date")
                .and_hms_opt(hour, minute, 0)
                .expect("valid time"),
        )
    }

    #[test]
    fn every_body_resolves_to_a_position() {
        let at = utc(2026, 11, 13, 12, 0);
        for body in Body::ALL {
            let position = Siderust
                .position(body, at)
                .unwrap_or_else(|e| panic!("{body:?}: {e}"));
            assert!(
                (0.0..360.0).contains(&position.longitude),
                "{body:?} longitude out of range: {}",
                position.longitude
            );
            assert!(
                position.latitude.abs() <= 90.0,
                "{body:?} latitude out of range: {}",
                position.latitude
            );
            assert!(
                position.distance_au > 0.0,
                "{body:?} has a non-positive distance"
            );
        }
    }

    #[test]
    fn distances_are_the_expected_order_of_magnitude() {
        // A geocentric/barycentric mix-up would show here before it showed in
        // a longitude: the Sun would sit about 0.005 AU from the Earth and the
        // Moon about 1 AU away.
        let at = utc(2026, 11, 13, 12, 0);
        let sun = Siderust.position(Body::Sun, at).unwrap().distance_au;
        let moon = Siderust.position(Body::Moon, at).unwrap().distance_au;
        let pluto = Siderust.position(Body::Pluto, at).unwrap().distance_au;
        assert!((0.98..1.02).contains(&sun), "Sun at {sun} AU");
        assert!((0.0023..0.0028).contains(&moon), "Moon at {moon} AU");
        assert!((28.0..52.0).contains(&pluto), "Pluto at {pluto} AU");
    }

    #[test]
    fn the_moon_is_the_fastest_body_in_longitude() {
        let at = utc(2026, 11, 13, 12, 0);
        let moon = Siderust.position(Body::Moon, at).unwrap().longitude_speed;
        assert!(
            (11.0..16.0).contains(&moon),
            "the Moon should cover 11-16 degrees a day, got {moon}"
        );
        for body in Body::ALL.iter().filter(|b| **b != Body::Moon) {
            let speed = Siderust.position(*body, at).unwrap().longitude_speed;
            assert!(
                speed.abs() < moon,
                "{body:?} moves at {speed} deg/day, faster than the Moon"
            );
        }
    }

    #[test]
    fn the_sun_crosses_the_horizon_twice_a_day_at_greenwich() {
        // Longitude 0, latitude 51.4769: one rising and one setting.
        let crossings = Siderust
            .altitude_crossings(
                Body::Sun,
                utc(2026, 6, 21, 0, 0),
                utc(2026, 6, 22, 0, 0),
                51.4769,
                0.0,
                0.0,
            )
            .unwrap();
        assert_eq!(crossings.len(), 2, "got {crossings:?}");
        assert!(crossings[0] < crossings[1], "not in ascending order");

        // The altitude must agree with the crossings it was searched for: the
        // Sun is up between them and down outside.
        let midpoint = crossings[0] + (crossings[1] - crossings[0]) / 2;
        let noon_altitude = Siderust
            .altitude(Body::Sun, midpoint, 51.4769, 0.0)
            .unwrap();
        assert!(
            noon_altitude > 0.0,
            "altitude at midday was {noon_altitude}"
        );
    }

    #[test]
    fn the_sun_never_sets_at_the_north_pole_in_june() {
        let crossings = Siderust
            .altitude_crossings(
                Body::Sun,
                utc(2026, 6, 21, 0, 0),
                utc(2026, 6, 22, 0, 0),
                89.9,
                0.0,
                0.0,
            )
            .unwrap();
        assert!(crossings.is_empty(), "got {crossings:?}");
        assert!(
            Siderust
                .altitude(Body::Sun, utc(2026, 6, 21, 3, 0), 89.9, 0.0)
                .unwrap()
                > 0.0
        );
    }

    #[test]
    fn an_empty_window_yields_no_crossings() {
        let at = utc(2026, 6, 21, 0, 0);
        assert!(Siderust
            .altitude_crossings(Body::Sun, at, at, 51.4769, 0.0, 0.0)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn pluto_has_an_altitude_and_rises_and_sets() {
        // Pluto has no provider in siderust, so this covers the local one.
        let altitude = Siderust
            .altitude(Body::Pluto, utc(2026, 11, 13, 12, 0), 51.4769, 0.0)
            .unwrap();
        assert!(
            altitude.abs() <= 90.0,
            "implausible Pluto altitude: {altitude}"
        );
        let crossings = Siderust
            .altitude_crossings(
                Body::Pluto,
                utc(2026, 11, 13, 0, 0),
                utc(2026, 11, 14, 0, 0),
                51.4769,
                0.0,
                0.0,
            )
            .unwrap();
        assert_eq!(crossings.len(), 2, "got {crossings:?}");
    }

    #[test]
    fn moon_illumination_agrees_with_horizons_at_full_and_new() {
        // Horizons quantity 10 (Illu%) for the Moon, geocentric, gives
        // 99.99901% at the first instant and 0.02355% at the second.
        let full = Siderust.moon_illumination(utc(2026, 3, 3, 11, 38)).unwrap();
        let new = Siderust.moon_illumination(utc(2026, 3, 19, 1, 23)).unwrap();
        assert!(
            (full - 0.9999901).abs() < 1e-4,
            "expected Horizons' 0.9999901 at full moon, got {full}"
        );
        assert!(
            (new - 0.0002355).abs() < 1e-4,
            "expected Horizons' 0.0002355 at new moon, got {new}"
        );
    }

    #[test]
    fn longitude_speed_is_a_central_difference_not_a_one_sided_one() {
        // Mercury stations retrograde on 2026-02-26. A one-sided difference
        // taken forward from the day before the station reads direct motion;
        // a central difference straddling the station reads near zero.
        let near_station = Siderust
            .position(Body::Mercury, utc(2026, 2, 26, 12, 0))
            .unwrap()
            .longitude_speed;
        assert!(
            near_station.abs() < 0.1,
            "expected near-zero motion at the station, got {near_station}"
        );
    }
}
