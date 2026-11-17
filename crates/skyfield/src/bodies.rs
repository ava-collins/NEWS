//! The ten bodies this project places, and the orb moieties they carry.

use std::error::Error;
use std::fmt;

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

    /// This body's position in [`Body::ALL`], used to index the moiety table.
    const fn index(self) -> usize {
        match self {
            Body::Sun => 0,
            Body::Moon => 1,
            Body::Mercury => 2,
            Body::Venus => 3,
            Body::Mars => 4,
            Body::Jupiter => 5,
            Body::Saturn => 6,
            Body::Uranus => 7,
            Body::Neptune => 8,
            Body::Pluto => 9,
        }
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

/// The default moiety scheme, embedded at compile time.
const MOIETIES_TOML: &str = include_str!("moieties.toml");

/// The orb scheme: each body's half-orb in degrees.
///
/// A pair's orb is the sum of its two bodies' moieties, and the aspect type
/// does not modify it.
///
/// This is a value rather than a method on [`Body`] because the spec requires
/// the scheme to be tunable *without a rebuild*: the scheme is contested among
/// practitioners and the author should be able to try a different one against
/// real days. [`Moieties::embedded`] supplies the default that ships with the
/// binary; [`Moieties::from_toml_str`] accepts a replacement loaded at runtime,
/// which is what makes the requirement satisfiable at all.
#[derive(Debug, Clone, PartialEq)]
pub struct Moieties {
    /// Degrees per body, indexed by [`Body::index`].
    degrees: [f64; Body::ALL.len()],
}

impl Moieties {
    /// The scheme compiled into the binary, from `moieties.toml`.
    ///
    /// # Panics
    ///
    /// Panics if the embedded `moieties.toml` is not a flat TOML table of body
    /// names to numbers covering all ten bodies. That file is compiled in, so a
    /// failure here is a build defect rather than a runtime condition, and
    /// `the_embedded_table_loads` covers it.
    pub fn embedded() -> Self {
        Self::parse(MOIETIES_TOML, &Self::FALLBACK)
            .expect("the embedded moieties.toml is a valid moiety table")
    }

    /// A scheme from caller-supplied TOML, overriding the embedded default.
    ///
    /// Keys are body names as `moieties.toml` spells them, matched without
    /// regard to case so that a hand-edited override need not guess. A key that
    /// is present replaces that body's default; a body left out keeps it. That
    /// way an override can adjust one value without restating all ten, which is
    /// what tuning actually looks like.
    ///
    /// A key that names no body is an error rather than being ignored: silently
    /// discarding `satrun = 5.0` would leave the author believing they had
    /// changed something.
    pub fn from_toml_str(toml: &str) -> Result<Self, MoietiesError> {
        Self::parse(toml, &Self::embedded())
    }

    /// `body`'s half-orb in degrees.
    pub fn for_body(&self, body: Body) -> f64 {
        self.degrees[body.index()]
    }

    /// The defaults the embedded table is itself parsed against.
    ///
    /// Only reached if `moieties.toml` omits a body, which
    /// [`Moieties::embedded`] then rejects. It exists so that `parse` has one
    /// code path rather than two.
    const FALLBACK: Self = Self {
        degrees: [f64::NAN; Body::ALL.len()],
    };

    fn parse(toml: &str, defaults: &Self) -> Result<Self, MoietiesError> {
        let table: std::collections::BTreeMap<String, f64> =
            toml::from_str(toml).map_err(|e| MoietiesError::Parse(e.to_string()))?;

        let mut degrees = defaults.degrees;
        for (key, value) in &table {
            let body = Body::ALL
                .iter()
                .find(|body| body.config_key().eq_ignore_ascii_case(key))
                .ok_or_else(|| MoietiesError::UnknownBody(key.clone()))?;
            if !value.is_finite() || *value <= 0.0 {
                return Err(MoietiesError::OutOfRange {
                    body: key.clone(),
                    value: *value,
                });
            }
            degrees[body.index()] = *value;
        }

        for body in Body::ALL {
            if !degrees[body.index()].is_finite() {
                return Err(MoietiesError::Missing(body.config_key()));
            }
        }
        Ok(Self { degrees })
    }
}

/// Why a moiety table could not be loaded.
#[derive(Debug, Clone, PartialEq)]
pub enum MoietiesError {
    /// The text is not valid TOML, or not a flat table of names to numbers.
    Parse(String),
    /// A key names no body in [`Body::ALL`].
    UnknownBody(String),
    /// A body has no moiety, in a table with no default to fall back on.
    Missing(&'static str),
    /// A moiety is not a positive, finite number of degrees.
    OutOfRange {
        /// The key as the table spelled it.
        body: String,
        /// The value found.
        value: f64,
    },
}

impl fmt::Display for MoietiesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MoietiesError::Parse(message) => {
                write!(
                    f,
                    "moiety table is not a flat TOML table of body names to degrees: {message}"
                )
            }
            MoietiesError::UnknownBody(key) => {
                write!(f, "moiety table names an unknown body: {key:?}")
            }
            MoietiesError::Missing(body) => {
                write!(f, "moiety table has no entry for {body}")
            }
            MoietiesError::OutOfRange { body, value } => {
                write!(
                    f,
                    "moiety for {body} is not a positive number of degrees: {value}"
                )
            }
        }
    }
}

impl Error for MoietiesError {}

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
    fn index_agrees_with_position_in_all() {
        for (position, body) in Body::ALL.iter().enumerate() {
            assert_eq!(body.index(), position, "{body:?} indexes the wrong slot");
        }
    }

    #[test]
    fn the_embedded_table_loads() {
        let moieties = Moieties::embedded();
        for body in Body::ALL {
            let moiety = moieties.for_body(body);
            assert!(
                moiety > 0.0 && moiety < 20.0,
                "{body:?} has an implausible moiety: {moiety}"
            );
        }
    }

    #[test]
    fn the_embedded_table_holds_the_values_the_spec_fixes() {
        let moieties = Moieties::embedded();
        assert_eq!(moieties.for_body(Body::Sun), 7.5);
        assert_eq!(moieties.for_body(Body::Moon), 6.0);
        assert_eq!(moieties.for_body(Body::Mercury), 3.5);
        assert_eq!(moieties.for_body(Body::Venus), 3.5);
        assert_eq!(moieties.for_body(Body::Mars), 3.5);
        assert_eq!(moieties.for_body(Body::Jupiter), 4.5);
        assert_eq!(moieties.for_body(Body::Saturn), 4.5);
        assert_eq!(moieties.for_body(Body::Uranus), 2.5);
        assert_eq!(moieties.for_body(Body::Neptune), 2.5);
        assert_eq!(moieties.for_body(Body::Pluto), 2.5);
    }

    #[test]
    fn luminaries_carry_wider_orbs_than_the_outer_planets() {
        // The hierarchy the scheme exists to encode: a Sun-Moon pair is in orb
        // far wider than a Uranus-Neptune one.
        let moieties = Moieties::embedded();
        let sun_moon = moieties.for_body(Body::Sun) + moieties.for_body(Body::Moon);
        let uranus_neptune = moieties.for_body(Body::Uranus) + moieties.for_body(Body::Neptune);
        assert_eq!(sun_moon, 13.5);
        assert_eq!(uranus_neptune, 5.0);
        assert!(sun_moon > uranus_neptune);
    }

    #[test]
    fn an_injected_table_overrides_the_embedded_one() {
        // The point of the type: tuning the scheme without a rebuild.
        let tuned = Moieties::from_toml_str("sun = 1.0\nmoon = 2.0\n").unwrap();
        assert_eq!(tuned.for_body(Body::Sun), 1.0);
        assert_eq!(tuned.for_body(Body::Moon), 2.0);
        assert_ne!(tuned, Moieties::embedded());
    }

    #[test]
    fn an_injected_table_keeps_the_defaults_it_does_not_mention() {
        let tuned = Moieties::from_toml_str("Sun = 1.0\n").unwrap();
        assert_eq!(tuned.for_body(Body::Sun), 1.0);
        for body in Body::ALL.iter().filter(|b| **b != Body::Sun) {
            assert_eq!(
                tuned.for_body(*body),
                Moieties::embedded().for_body(*body),
                "{body:?} should have kept its default"
            );
        }
    }

    #[test]
    fn an_injected_table_may_replace_every_body() {
        let all = Body::ALL
            .iter()
            .enumerate()
            .map(|(i, body)| format!("{} = {}\n", body.config_key(), i + 1))
            .collect::<String>();
        let tuned = Moieties::from_toml_str(&all).unwrap();
        for (i, body) in Body::ALL.iter().enumerate() {
            assert_eq!(tuned.for_body(*body), (i + 1) as f64);
        }
    }

    #[test]
    fn a_misspelled_body_is_an_error_rather_than_being_ignored() {
        // Silently discarding the key would leave the author believing they
        // had retuned Saturn.
        let err = Moieties::from_toml_str("satrun = 5.0\n").unwrap_err();
        assert_eq!(err, MoietiesError::UnknownBody("satrun".to_owned()));
        assert!(err.to_string().contains("satrun"));
    }

    #[test]
    fn malformed_toml_is_an_error() {
        let err = Moieties::from_toml_str("Sun = \"wide\"\n").unwrap_err();
        assert!(
            matches!(err, MoietiesError::Parse(_)),
            "expected a parse error, got {err:?}"
        );
        assert!(Moieties::from_toml_str("Sun =").is_err());
    }

    #[test]
    fn a_non_positive_moiety_is_an_error() {
        // A zero or negative half-orb would make every aspect of that body
        // either never or always in orb, which is not a tuning choice.
        for bad in ["Sun = 0.0", "Sun = -1.0", "Sun = nan"] {
            let err = Moieties::from_toml_str(bad).unwrap_err();
            assert!(
                matches!(err, MoietiesError::OutOfRange { .. }),
                "{bad:?} should be out of range, got {err:?}"
            );
        }
    }
}
