//! The ephemeris boundary.
//!
//! Every ephemeris query in this project goes through [`Ephemeris`]. The spec
//! names this seam a required mitigation for the AGPL engine: it is what makes
//! swapping `siderust` for another backend a matter of writing one adapter
//! rather than rewriting the astrology. A boundary some call sites bypass is
//! not a boundary, so the trait covers positions, topocentric altitude and
//! lunar illumination — everything the later tasks ask the sky for.
//!
//! The trait deals only in primitives, so that the zodiac, aspect and phase
//! types built on top of it in later tasks need not exist for it to compile.

pub mod siderust;

use std::error::Error;
use std::fmt;

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::bodies::Body;

// `self::` because this module is named after the crate it adapts, and a bare
// `siderust::` here would be ambiguous between the two.
pub use self::siderust::Siderust;

/// A body's apparent geocentric position on the ecliptic.
///
/// Longitude and latitude are in degrees, referred to the true equinox and
/// ecliptic of date — the tropical zodiac's frame. Longitude runs `[0, 360)`
/// eastward from the vernal point.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct EclipticPosition {
    /// Apparent geocentric ecliptic longitude in degrees, `[0, 360)`.
    pub longitude: f64,
    /// Apparent geocentric ecliptic latitude in degrees.
    pub latitude: f64,
    /// Distance from the Earth's centre in astronomical units.
    pub distance_au: f64,
    /// Rate of change of `longitude` in degrees per day. Negative when the
    /// body is retrograde.
    pub longitude_speed: f64,
}

/// First instant the [`Ephemeris`] contract covers: 1961-01-01T00:00:00Z.
///
/// This is when UTC itself begins. Before it there is no leap-second history to
/// label a civil instant with, so the time layer cannot convert the input at
/// all — the bound is about the *calendar*, not the celestial mechanics. The
/// theories reach much further back (VSOP87 over ±2000 years, ELP2000-82B over
/// 1000-3000 CE, the Meeus/Williams Pluto series over 1885-2099), and none of
/// that helps without a civil label.
pub const SUPPORTED_FROM: DateTime<Utc> = unix_instant(-283_996_800);

/// First instant past the [`Ephemeris`] contract's coverage: 2033-09-01T00:00:00Z.
///
/// Exclusive, so 2033-08-31T23:59:59Z is supported and this instant is not.
///
/// Set by the ΔT prediction horizon of the time data compiled into the backend,
/// which is what the topocentric altitude path needs in order to reach UT1 and
/// hence sidereal time. At the time of writing that horizon is 2033-10-01
/// (MJD 63 871) and the backend **panics** past it rather than returning an
/// error, so this bound sits a month inside it: the crossing search samples up
/// to two days beyond the window it is given, and a month is comfortable margin
/// for that. `supported_until_stays_inside_the_backends_delta_t_horizon` ties
/// this constant to the horizon the backend actually reports, so updating
/// `siderust` fails that test rather than silently leaving range unused — or,
/// worse, reintroducing the panic.
///
/// Positions alone would reach to 2099 and lunar illumination further still,
/// since neither needs UT1. The contract is one range for all four methods
/// because `Sky` calls positions and altitudes together, which makes the
/// intersection the only range a caller can actually rely on.
pub const SUPPORTED_UNTIL: DateTime<Utc> = unix_instant(2_009_145_600);

/// The two bounds above are written as Unix timestamps because `DateTime`
/// cannot be built from a calendar date in a `const`.
/// `supported_bounds_are_the_dates_documented` checks each one against the date
/// its documentation claims, so the numbers are verified rather than trusted.
const fn unix_instant(seconds: i64) -> DateTime<Utc> {
    match DateTime::from_timestamp(seconds, 0) {
        Some(instant) => instant,
        None => panic!("supported-range bound is a representable instant"),
    }
}

/// Whether `at` is inside the range the [`Ephemeris`] contract covers.
pub fn is_supported(at: DateTime<Utc>) -> bool {
    (SUPPORTED_FROM..SUPPORTED_UNTIL).contains(&at)
}

/// Why an ephemeris query could not be answered.
///
/// The error type every fallible function in this crate returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EphemerisError {
    /// The instant lies outside the range the backend can place bodies in,
    /// `[`[`SUPPORTED_FROM`]`, `[`SUPPORTED_UNTIL`]`)`.
    ///
    /// Also covers an instant the leap-second history cannot label, which is
    /// the same question — whether the instant is one the engine can speak
    /// about — reached by a different route.
    OutOfRange(DateTime<Utc>),
    /// The backend failed for a reason of its own.
    Backend(String),
}

impl fmt::Display for EphemerisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EphemerisError::OutOfRange(at) => {
                write!(
                    f,
                    "no ephemeris coverage for {at}: supported range is \
                     {SUPPORTED_FROM} up to {SUPPORTED_UNTIL}"
                )
            }
            EphemerisError::Backend(message) => {
                write!(f, "ephemeris backend failed: {message}")
            }
        }
    }
}

impl Error for EphemerisError {}

/// The engine seam: everything this project asks of an ephemeris.
///
/// # Supported range
///
/// Every method answers for instants in `[`[`SUPPORTED_FROM`]`, `[`SUPPORTED_UNTIL`]`)`
/// — 1961-01-01 up to but not including 2033-09-01 — and returns
/// [`EphemerisError::OutOfRange`] outside it. Callers may rely on that: an
/// instant inside the range will not be refused for being out of range, and one
/// outside it will not be answered.
///
/// The range is enforced rather than documented and hoped for, because neither
/// way of leaving it announces itself:
///
/// - An analytical theory evaluated past its interval of validity does not
///   fail. It extrapolates, and returns a smooth, plausible, wrong answer —
///   the one failure mode this boundary exists to prevent.
/// - Past the backend's ΔT horizon the altitude path *panics* rather than
///   returning an error. Task 9 takes the instant from an HTTP request, so an
///   unchecked instant there is a crash, not a bad answer.
///
/// An implementation backed by a different engine may cover more than this and
/// still satisfy the trait; it must not cover less.
pub trait Ephemeris {
    /// Apparent geocentric ecliptic position of `body` at `at`.
    ///
    /// # Errors
    ///
    /// [`EphemerisError::OutOfRange`] if `at` is outside the supported range.
    fn position(&self, body: Body, at: DateTime<Utc>) -> Result<EclipticPosition, EphemerisError>;

    /// Apparent geocentric ecliptic longitude of `body` at `at`, in degrees,
    /// `[0, 360)` — [`EclipticPosition::longitude`] on its own.
    ///
    /// It has its own method because the aspect search asks for longitude and
    /// nothing else at a few hundred instants per request, while
    /// [`EclipticPosition::longitude_speed`] costs an implementation that
    /// differences neighbouring instants two further evaluations it then
    /// throws away. The default answers from [`Ephemeris::position`], so an
    /// implementation for which the distinction buys nothing need not say
    /// anything; one that can answer the narrower question more cheaply
    /// overrides it. Either way the answer must equal what
    /// [`Ephemeris::position`] reports.
    ///
    /// # Errors
    ///
    /// [`EphemerisError::OutOfRange`] if `at` is outside the supported range.
    fn longitude(&self, body: Body, at: DateTime<Utc>) -> Result<f64, EphemerisError> {
        self.position(body, at).map(|position| position.longitude)
    }

    /// Topocentric altitude in degrees. No atmospheric refraction applied.
    ///
    /// # Errors
    ///
    /// [`EphemerisError::OutOfRange`] if `at` is outside the supported range.
    fn altitude(
        &self,
        body: Body,
        at: DateTime<Utc>,
        lat: f64,
        lon: f64,
    ) -> Result<f64, EphemerisError>;

    /// Instants within [from, to) where altitude crosses `threshold_degrees`,
    /// ascending order. Empty when there is no crossing.
    ///
    /// # Errors
    ///
    /// [`EphemerisError::OutOfRange`] if any part of `[from, to)` lies outside
    /// the supported range. Because `to` is exclusive it may equal
    /// [`SUPPORTED_UNTIL`], so a window can run to the very end of coverage.
    fn altitude_crossings(
        &self,
        body: Body,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        lat: f64,
        lon: f64,
        threshold_degrees: f64,
    ) -> Result<Vec<DateTime<Utc>>, EphemerisError>;

    /// Illuminated fraction of the Moon's disc, 0.0 to 1.0, geocentric.
    ///
    /// # Errors
    ///
    /// [`EphemerisError::OutOfRange`] if `at` is outside the supported range.
    fn moon_illumination(&self, at: DateTime<Utc>) -> Result<f64, EphemerisError>;
}
