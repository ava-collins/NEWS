//! Accuracy suite: `Ephemeris::altitude` against JPL Horizons.
//!
//! The fixture holds airless apparent topocentric elevations of the Sun and
//! Moon at two sites and six instants spread across 1995-2030. See
//! `tests/fixtures/horizons-altitude.json` for the exact query. Refraction is
//! switched off in that query (`APPARENT='AIRLESS'`) rather than corrected for
//! here, because `siderust` applies none: the two are comparable at every
//! altitude, horizon included, so no case is excluded.
//!
//! Worst observed error against the fixture, in degrees:
//!
//! | Body | Error |
//! |------|-------|
//! | Sun  | 0.0066 (24 arcseconds) |
//! | Moon | 1.27 |
//!
//! Each tolerance is roughly twice the worst error observed for that body, and
//! the test fails if either grows past ten times it — see the note on that
//! guard, which fires for an engine improvement just as readily as for a
//! tolerance quietly widened.
//!
//! The two bodies are asymmetric and the test does not hide it. The Sun agrees
//! to a few hundredths of a degree, which is what sunrise and sunset need. The
//! Moon does not: errors range from 0.001 to 1.27 degrees and are not a
//! constant parallax offset (the geocentric-versus-topocentric difference would
//! be at most about 1 degree, always lower for Horizons, and would vanish at
//! the zenith; the observed errors are larger than that at some instants and
//! near zero at low altitude at others). The cause is inside `siderust`'s lunar
//! altitude path and is not diagnosed here. Until it is, **do not use the
//! Moon's altitude, or `altitude_crossings` for the Moon, to produce a
//! user-visible moonrise or moonset time**: it can be several minutes out. The
//! Moon tolerance below is a regression bound on a known defect, not an
//! accuracy claim.

use chrono::{DateTime, Utc};
use serde::Deserialize;
use skyfield::{Body, Ephemeris, Siderust};

const SUN_TOLERANCE_DEGREES: f64 = 0.015;
/// A REGRESSION BOUND on a known engine defect, not an accuracy claim: see the
/// module documentation.
const MOON_TOLERANCE_DEGREES: f64 = 2.5;

#[derive(Deserialize)]
struct Fixture {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    site: String,
    latitude: f64,
    longitude: f64,
    body: String,
    instant: String,
    elevation: f64,
}

#[test]
fn altitude_matches_horizons() {
    let fixture: Fixture = serde_json::from_str(include_str!("fixtures/horizons-altitude.json"))
        .expect("fixture is valid JSON");
    assert!(fixture.cases.len() >= 12, "fixture shrank");

    let mut worst = [0.0_f64; 2];
    for case in &fixture.cases {
        let (body, slot, tolerance) = match case.body.as_str() {
            "Sun" => (Body::Sun, 0, SUN_TOLERANCE_DEGREES),
            "Moon" => (Body::Moon, 1, MOON_TOLERANCE_DEGREES),
            other => panic!("unexpected body {other}"),
        };
        let instant = DateTime::parse_from_rfc3339(&case.instant)
            .expect("fixture instants are RFC 3339")
            .with_timezone(&Utc);
        let got = Siderust
            .altitude(body, instant, case.latitude, case.longitude)
            .unwrap();
        let error = (got - case.elevation).abs();
        worst[slot] = worst[slot].max(error);
        assert!(
            error <= tolerance,
            "{} {} at {}: got {got}, Horizons {}, error {error} deg",
            case.site,
            case.body,
            case.instant,
            case.elevation
        );
    }
    println!(
        "worst observed error: Sun {:.4} deg (tolerance {SUN_TOLERANCE_DEGREES}), \
         Moon {:.4} deg (tolerance {MOON_TOLERANCE_DEGREES})",
        worst[0], worst[1]
    );
    // Guard against the tolerances going slack. This fires for two opposite
    // reasons and cannot tell them apart, so the message must name both: a
    // tolerance someone widened to silence a real regression, or an engine
    // that got better. The Moon tolerance is a regression bound on a defect
    // `siderust` is expected to fix, and a `siderust` bump is already
    // scheduled by the staleness alarm, so the second reason is a certainty
    // and not a hypothesis — and the alarm will fire in the same run, where a
    // message reading only "slack" would be the wrong one of two.
    //
    // The factor was three, which left the Sun 1.3x of headroom: a 33 per cent
    // accuracy improvement broke the build. Ten leaves each body room to
    // improve several-fold while still catching a tolerance widened well past
    // the evidence for it.
    for (slot, body, tolerance) in [
        (0, "Sun", SUN_TOLERANCE_DEGREES),
        (1, "Moon", MOON_TOLERANCE_DEGREES),
    ] {
        assert!(
            worst[slot] > tolerance / 10.0,
            "the {body} tolerance of {tolerance} deg is slack against a worst \
             observed error of {:.4} deg — or the engine improved. Either way, \
             re-derive the tolerance from the printed worst case rather than \
             widening this guard.",
            worst[slot]
        );
    }
}
