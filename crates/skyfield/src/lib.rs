//! Pure domain crate: ephemeris and astrology, no I/O.

mod angles;

pub mod aspects;
pub mod bodies;
pub mod engine;
pub mod events;
pub mod rulers;
pub mod sky;
pub mod zodiac;

pub use aspects::{aspects_for, pair_orb, pair_orb_for, Aspect, AspectEvent, Band};
pub use bodies::{Body, Moieties, MoietiesError};
pub use engine::{
    is_supported, EclipticPosition, Ephemeris, EphemerisError, Siderust, SUPPORTED_FROM,
    SUPPORTED_UNTIL,
};
pub use events::{
    moon_phase, solar_day, DayLength, MoonPhase, PhaseName, SUNRISE_ALTITUDE_DEGREES,
};
pub use rulers::{current_hour, day_ruler, planetary_hours, PlanetaryHour};
pub use sky::{sky_at, sky_is_supported, Observer, Sky, SKY_SUPPORTED_FROM, SKY_SUPPORTED_UNTIL};
pub use zodiac::{to_zodiac, Sign, ZodiacPosition};
