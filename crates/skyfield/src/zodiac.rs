//! Zodiacal notation: turning an ecliptic longitude into sign, degrees and minutes.

use serde::Serialize;

/// One of the twelve tropical signs, each a 30-degree arc of the ecliptic
/// counted eastward from the vernal point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum Sign {
    /// 0-30 degrees.
    Aries,
    /// 30-60 degrees.
    Taurus,
    /// 60-90 degrees.
    Gemini,
    /// 90-120 degrees.
    Cancer,
    /// 120-150 degrees.
    Leo,
    /// 150-180 degrees.
    Virgo,
    /// 180-210 degrees.
    Libra,
    /// 210-240 degrees.
    Scorpio,
    /// 240-270 degrees.
    Sagittarius,
    /// 270-300 degrees.
    Capricorn,
    /// 300-330 degrees.
    Aquarius,
    /// 330-360 degrees.
    Pisces,
}

impl Sign {
    const ALL: [Sign; 12] = [
        Sign::Aries,
        Sign::Taurus,
        Sign::Gemini,
        Sign::Cancer,
        Sign::Leo,
        Sign::Virgo,
        Sign::Libra,
        Sign::Scorpio,
        Sign::Sagittarius,
        Sign::Capricorn,
        Sign::Aquarius,
        Sign::Pisces,
    ];

    /// The sign's astrological glyph, as the plain Unicode symbol (no emoji
    /// presentation selector).
    pub fn glyph(&self) -> char {
        match self {
            Sign::Aries => '\u{2648}',
            Sign::Taurus => '\u{2649}',
            Sign::Gemini => '\u{264A}',
            Sign::Cancer => '\u{264B}',
            Sign::Leo => '\u{264C}',
            Sign::Virgo => '\u{264D}',
            Sign::Libra => '\u{264E}',
            Sign::Scorpio => '\u{264F}',
            Sign::Sagittarius => '\u{2650}',
            Sign::Capricorn => '\u{2651}',
            Sign::Aquarius => '\u{2652}',
            Sign::Pisces => '\u{2653}',
        }
    }
}

/// A longitude written the way an ephemeris prints it: sign, whole degrees
/// within the sign (`0..30`) and whole arcminutes (`0..60`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ZodiacPosition {
    /// The sign the longitude falls in.
    pub sign: Sign,
    /// Whole degrees into the sign, `0..30`.
    pub degrees: u8,
    /// Whole arcminutes past `degrees`, `0..60`. Truncated, never rounded up.
    pub minutes: u8,
}

const ARCSECONDS_PER_DEGREE: f64 = 3600.0;
const ARCSECONDS_PER_CIRCLE: u64 = 360 * 3600;
const ARCSECONDS_PER_SIGN: u64 = 30 * 3600;

/// Express an ecliptic longitude in degrees as sign, degrees and arcminutes.
///
/// The longitude is wrapped into `[0, 360)`, so `360.0` is `0 Aries 00'`.
///
/// Minutes are **truncated**, not rounded: rounding `29 59.7'` up would print
/// `30 00'` within a sign. Truncation is applied to a longitude that has first
/// been rounded to the nearest *arcsecond*, and that order matters. A decimal
/// longitude such as `220.2333` is `10 degrees 13.998'` in binary floating
/// point, and truncating that directly prints `10 13'` for a value whose
/// four-decimal-place author plainly meant `10 14'`. An arcsecond is far below
/// any precision this project's positions carry, so snapping to it removes the
/// representation noise without moving a position anyone can measure. Doing it
/// on the whole circle (before splitting into signs) lets a longitude like
/// `29.99999` carry cleanly into the next sign instead of printing `30 00'`.
pub fn to_zodiac(ecliptic_longitude: f64) -> ZodiacPosition {
    let total = (ecliptic_longitude.rem_euclid(360.0) * ARCSECONDS_PER_DEGREE).round() as u64
        % ARCSECONDS_PER_CIRCLE;
    let sign = Sign::ALL[(total / ARCSECONDS_PER_SIGN) as usize];
    let within = total % ARCSECONDS_PER_SIGN;
    ZodiacPosition {
        sign,
        degrees: (within / 3600) as u8,
        minutes: (within % 3600 / 60) as u8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_ecliptic_longitude_as_sign_degrees_minutes() {
        let z = to_zodiac(220.2333);
        assert_eq!(z.sign, Sign::Scorpio);
        assert_eq!((z.degrees, z.minutes), (10, 14));
    }

    #[test]
    fn wraps_at_the_aries_point() {
        assert_eq!(to_zodiac(360.0).sign, Sign::Aries);
        assert_eq!(to_zodiac(0.0).degrees, 0);
    }

    #[test]
    fn minutes_are_truncated_not_rounded_and_never_reach_thirty_degrees() {
        // 29 degrees 59' 56" within Aries truncates to 29 59, and a longitude
        // within half an arcsecond of the boundary carries over into Taurus
        // rather than printing 30 00.
        let z = to_zodiac(29.999);
        assert_eq!((z.sign, z.degrees, z.minutes), (Sign::Aries, 29, 59));
        let z = to_zodiac(29.999999);
        assert_eq!((z.sign, z.degrees, z.minutes), (Sign::Taurus, 0, 0));
        let z = to_zodiac(359.999999);
        assert_eq!((z.sign, z.degrees, z.minutes), (Sign::Aries, 0, 0));
    }

    #[test]
    fn negative_longitudes_wrap() {
        let z = to_zodiac(-0.5);
        assert_eq!((z.sign, z.degrees, z.minutes), (Sign::Pisces, 29, 30));
    }

    #[test]
    fn every_sign_has_a_distinct_glyph() {
        let glyphs: std::collections::HashSet<char> = Sign::ALL.iter().map(Sign::glyph).collect();
        assert_eq!(glyphs.len(), 12);
        assert_eq!(Sign::Aries.glyph(), '\u{2648}');
    }

    #[test]
    fn a_longitude_just_below_a_cusp_never_renders_as_thirty_degrees() {
        for sign in 0..12 {
            let cusp = f64::from(sign) * 30.0;
            for epsilon in [1e-12, 1e-9, 1e-6, 1e-5, 1e-4, 1e-3] {
                let longitude = (cusp + 30.0 - epsilon).rem_euclid(360.0);
                let z = to_zodiac(longitude);
                assert!(z.degrees < 30, "{longitude} gave {z:?}");
                assert!(z.minutes < 60, "{longitude} gave {z:?}");
            }
        }
    }
}
