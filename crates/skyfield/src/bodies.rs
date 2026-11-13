//! The ten bodies this project places, and the orb moiety each one carries.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Serialize;

/// A body whose position the sky page reports.
///
/// Ten of them: the two luminaries and the eight planets of traditional
/// practice, Pluto included. The Earth is not among them, being the vantage
/// point rather than a body in the sky.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum Body {
    /// The Sun.
    Sun,
    /// The Moon.
    Moon,
    /// Mercury.
    Mercury,
    /// Venus.
    Venus,
    /// Mars.
    Mars,
    /// Jupiter.
    Jupiter,
    /// Saturn.
    Saturn,
    /// Uranus.
    Uranus,
    /// Neptune.
    Neptune,
    /// Pluto.
    Pluto,
}

impl Body {
    /// Every body, in the traditional order outwards from the Sun.
    pub const ALL: [Body; 10] = [
        Body::Sun,
        Body::Moon,
        Body::Mercury,
        Body::Venus,
        Body::Mars,
        Body::Jupiter,
        Body::Saturn,
        Body::Uranus,
        Body::Neptune,
        Body::Pluto,
    ];

    /// This body's half-orb in degrees, from `moieties.toml`.
    ///
    /// A pair's orb is the sum of its two bodies' moieties; the aspect type
    /// does not modify it.
    ///
    /// # Panics
    ///
    /// Panics if `moieties.toml` is not a flat TOML table of body names to
    /// numbers, or omits a body. The file is compiled into the binary, so a
    /// failure here is a build defect rather than a runtime condition, and
    /// `every_body_has_a_moiety` covers it.
    pub fn moiety(&self) -> f64 {
        moieties()[self]
    }

    /// The key this body is spelled with in `moieties.toml`.
    const fn config_key(self) -> &'static str {
        match self {
            Body::Sun => "Sun",
            Body::Moon => "Moon",
            Body::Mercury => "Mercury",
            Body::Venus => "Venus",
            Body::Mars => "Mars",
            Body::Jupiter => "Jupiter",
            Body::Saturn => "Saturn",
            Body::Uranus => "Uranus",
            Body::Neptune => "Neptune",
            Body::Pluto => "Pluto",
        }
    }
}

/// The moiety scheme, as configuration rather than Rust constants: the spec
/// treats the orb scheme as tunable because it is contested among
/// practitioners, so the numbers live in one editable file.
const MOIETIES_TOML: &str = include_str!("moieties.toml");

fn moieties() -> &'static HashMap<Body, f64> {
    static TABLE: OnceLock<HashMap<Body, f64>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let configured: HashMap<String, f64> = toml::from_str(MOIETIES_TOML)
            .expect("moieties.toml is a flat TOML table of body names to degrees");
        Body::ALL
            .iter()
            .map(|body| {
                let key = body.config_key();
                let moiety = *configured
                    .get(key)
                    .unwrap_or_else(|| panic!("moieties.toml has no entry for {key}"));
                (*body, moiety)
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_lists_every_variant_once() {
        let mut seen = Body::ALL.to_vec();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), Body::ALL.len(), "Body::ALL repeats a variant");
    }

    #[test]
    fn every_body_has_a_moiety() {
        for body in Body::ALL {
            let moiety = body.moiety();
            assert!(
                moiety > 0.0 && moiety < 20.0,
                "{body:?} has an implausible moiety: {moiety}"
            );
        }
    }

    #[test]
    fn moieties_come_from_the_configuration_file() {
        // The values the spec fixes, read back through the configuration path.
        assert_eq!(Body::Sun.moiety(), 7.5);
        assert_eq!(Body::Moon.moiety(), 6.0);
        assert_eq!(Body::Mercury.moiety(), 3.5);
        assert_eq!(Body::Saturn.moiety(), 4.5);
        assert_eq!(Body::Pluto.moiety(), 2.5);
    }

    #[test]
    fn luminaries_carry_wider_orbs_than_the_outer_planets() {
        // The hierarchy the scheme exists to encode: a Sun-Moon pair is in orb
        // far wider than a Uranus-Neptune one.
        let sun_moon = Body::Sun.moiety() + Body::Moon.moiety();
        let uranus_neptune = Body::Uranus.moiety() + Body::Neptune.moiety();
        assert_eq!(sun_moon, 13.5);
        assert_eq!(uranus_neptune, 5.0);
        assert!(sun_moon > uranus_neptune);
    }
}
