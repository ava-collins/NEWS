//! Pure domain crate: ephemeris and astrology, no I/O.

// Declared now, with its `serde` feature, because `chrono_tz::Tz` does not
// implement `Serialize` without it and the observer type that carries a
// timezone lands in a later task. The import keeps the dependency from reading
// as unused until then.
use chrono_tz as _;

mod angles;

pub mod aspects;
pub mod bodies;
pub mod engine;
pub mod events;
pub mod rulers;
pub mod zodiac;

pub use aspects::{aspects_for, pair_orb, pair_orb_for, Aspect, AspectEvent, Band};
pub use bodies::{Body, Moieties, MoietiesError};
pub use engine::{
    is_supported, EclipticPosition, Ephemeris, EphemerisError, Siderust, SUPPORTED_FROM,
    SUPPORTED_UNTIL,
};
pub use events::{moon_phase, solar_day, DayLength, MoonPhase, PhaseName};
pub use rulers::{current_hour, day_ruler, planetary_hours, PlanetaryHour};
pub use zodiac::{to_zodiac, Sign, ZodiacPosition};
