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

/// Why an ephemeris query could not be answered.
///
/// The error type every fallible function in this crate returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EphemerisError {
    /// The instant lies outside the range the backend can place bodies in.
    OutOfRange(DateTime<Utc>),
    /// The backend failed for a reason of its own.
    Backend(String),
}

impl fmt::Display for EphemerisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EphemerisError::OutOfRange(at) => {
                write!(f, "no ephemeris coverage for {at}")
            }
            EphemerisError::Backend(message) => {
                write!(f, "ephemeris backend failed: {message}")
            }
        }
    }
}

impl Error for EphemerisError {}

/// The engine seam: everything this project asks of an ephemeris.
pub trait Ephemeris {
    /// Apparent geocentric ecliptic position of `body` at `at`.
    fn position(&self, body: Body, at: DateTime<Utc>) -> Result<EclipticPosition, EphemerisError>;

    /// Topocentric altitude in degrees. No atmospheric refraction applied.
    fn altitude(
        &self,
        body: Body,
        at: DateTime<Utc>,
        lat: f64,
        lon: f64,
    ) -> Result<f64, EphemerisError>;

    /// Instants within [from, to) where altitude crosses `threshold_degrees`,
    /// ascending order. Empty when there is no crossing.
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
    fn moon_illumination(&self, at: DateTime<Utc>) -> Result<f64, EphemerisError>;
}
