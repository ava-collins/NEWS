//! Accuracy suite: the `siderust` adapter against JPL Horizons.
//!
//! The fixture holds apparent geocentric ecliptic-of-date longitudes and
//! latitudes for all ten bodies at seven instants spread across 1990-2030.
//! See `tests/fixtures/horizons.json` for the exact query that produced it.
//!
//! Tolerances are per body because the methods behind them differ: truncated
//! VSOP87 for the planets, ELP2000-82B for the Moon, and the Meeus/Williams
//! series for Pluto. Each is roughly twice the worst error observed against the
//! fixture, with a one-arcsecond floor. Worst observed error, in arcseconds:
//!
//! | Body | Longitude | Latitude | Tolerance |
//! |---------|------|------|------|
//! | Sun     | 0.01 | 0.05 | 1.0 |
//! | Moon    | 0.28 | 0.06 | 1.0 |
//! | Mercury | 0.03 | 0.05 | 1.0 |
//! | Venus   | 0.02 | 0.07 | 1.0 |
//! | Mars    | 0.03 | 0.04 | 1.0 |
//! | Jupiter | 0.24 | 0.10 | 1.0 |
//! | Saturn  | 0.28 | 0.08 | 1.0 |
//! | Uranus  | 1.48 | 0.02 | 3.0 |
//! | Neptune | 1.50 | 0.07 | 3.0 |
//! | Pluto   | 0.57 | 0.21 | 1.5 |
//!
//! The floor exists because twice the Sun's observed 0.01 arcseconds would be
//! brittle without buying anything: the tolerances only need to be well inside
//! the error a mistaken convention produces, and they are. Measured against
//! this fixture by deliberately breaking each step of the pipeline:
//!
//! - nutation dropped (mean rather than true equinox of date): 15.9-18.9"
//! - annual aberration dropped: 19.4-20.9"
//! - light time dropped: 0.02" for the Sun, 4.3-40.0" for everything else
//! - geocentric conversion dropped (barycentric positions): up to 39 897"
//!
//! The Sun's light-time figure is small for a real reason rather than a
//! suspicious one: in barycentric coordinates the Sun hardly moves, so the
//! classic -20.5" solar light-time correction turns up here as aberration
//! instead, which is the 20.84" on the line above.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use serde::Deserialize;
use skyfield::{Body, Ephemeris, Siderust};

#[derive(Deserialize)]
struct Fixture {
    cases: Vec<RawCase>,
}

#[derive(Deserialize)]
struct RawCase {
    instant: String,
    bodies: BTreeMap<String, Expected>,
}

#[derive(Deserialize, Clone, Copy)]
struct Expected {
    longitude: f64,
    latitude: f64,
}

struct Case {
    instant: DateTime<Utc>,
    bodies: Vec<(Body, Expected)>,
}

fn load_fixtures() -> Vec<Case> {
    let raw = include_str!("fixtures/horizons.json");
    let fixture: Fixture = serde_json::from_str(raw).expect("fixture is valid JSON");
    assert!(
        fixture.cases.len() >= 6,
        "the spec asks for at least six instants, found {}",
        fixture.cases.len()
    );

    fixture
        .cases
        .into_iter()
        .map(|case| {
            let instant = case
                .instant
                .parse::<DateTime<Utc>>()
                .unwrap_or_else(|e| panic!("instant {:?} is not RFC 3339: {e}", case.instant));
            let bodies = case
                .bodies
                .into_iter()
                .map(|(name, expected)| (body_named(&name), expected))
                .collect::<Vec<_>>();
            assert_eq!(
                bodies.len(),
                Body::ALL.len(),
                "case {instant} does not cover all ten bodies"
            );
            Case { instant, bodies }
        })
        .collect()
}

fn body_named(name: &str) -> Body {
    match name {
        "Sun" => Body::Sun,
        "Moon" => Body::Moon,
        "Mercury" => Body::Mercury,
        "Venus" => Body::Venus,
        "Mars" => Body::Mars,
        "Jupiter" => Body::Jupiter,
        "Saturn" => Body::Saturn,
        "Uranus" => Body::Uranus,
        "Neptune" => Body::Neptune,
        "Pluto" => Body::Pluto,
        other => panic!("fixture names an unknown body: {other:?}"),
    }
}

fn utc(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
    Utc.from_utc_datetime(
        &NaiveDate::from_ymd_opt(year, month, day)
            .expect("valid date")
            .and_hms_opt(hour, minute, 0)
            .expect("valid time"),
    )
}

/// Smallest absolute difference between two angles in degrees, in arcseconds.
fn angular_error_arcsec(got: f64, expected: f64) -> f64 {
    let mut diff = (got - expected).rem_euclid(360.0);
    if diff > 180.0 {
        diff -= 360.0;
    }
    diff.abs() * 3600.0
}

/// Per-body tolerance in arcseconds, for longitude and latitude alike.
///
/// Derived from observed error, not from what the method is hoped to deliver.
/// See the module documentation for the measurements behind each figure, and
/// do not loosen one past what the fixture shows.
fn tolerance_arcsec(body: Body) -> f64 {
    match body {
        Body::Sun
        | Body::Moon
        | Body::Mercury
        | Body::Venus
        | Body::Mars
        | Body::Jupiter
        | Body::Saturn => 1.0,
        // Meeus/Williams quotes 0.5" in longitude for Pluto, and that is what
        // the fixture shows.
        Body::Pluto => 1.5,
        // Truncated VSOP87 is weakest on the ice giants.
        Body::Uranus | Body::Neptune => 3.0,
    }
}

#[test]
fn positions_match_horizons_within_per_body_tolerance() {
    let eph = Siderust;
    let mut worst: BTreeMap<String, f64> = BTreeMap::new();

    for case in load_fixtures() {
        for (body, expected) in case.bodies {
            let got = eph.position(body, case.instant).unwrap();
            let err_arcsec = angular_error_arcsec(got.longitude, expected.longitude);
            let seen = worst.entry(format!("{body:?}")).or_insert(0.0);
            *seen = seen.max(err_arcsec);
            assert!(
                err_arcsec <= tolerance_arcsec(body),
                "{body:?} at {}: {err_arcsec:.1}\" exceeds {:.1}\"",
                case.instant,
                tolerance_arcsec(body)
            );
        }
    }

    // Printed so the per-body tolerances above can be re-derived from evidence
    // when the engine or its coefficient tables change. Run with --nocapture.
    println!("worst observed longitude error, arcseconds:");
    for (body, err) in &worst {
        println!("  {body:<8} {err:8.2}");
    }
}

#[test]
fn latitudes_match_horizons_within_per_body_tolerance() {
    let eph = Siderust;
    let mut worst: BTreeMap<String, f64> = BTreeMap::new();

    for case in load_fixtures() {
        for (body, expected) in case.bodies {
            let got = eph.position(body, case.instant).unwrap();
            let err_arcsec = (got.latitude - expected.latitude).abs() * 3600.0;
            let seen = worst.entry(format!("{body:?}")).or_insert(0.0);
            *seen = seen.max(err_arcsec);
            assert!(
                err_arcsec <= tolerance_arcsec(body),
                "{body:?} at {}: latitude off by {err_arcsec:.1}\", exceeds {:.1}\"",
                case.instant,
                tolerance_arcsec(body)
            );
        }
    }

    println!("worst observed latitude error, arcseconds:");
    for (body, err) in &worst {
        println!("  {body:<8} {err:8.2}");
    }
}

#[test]
fn retrograde_mercury_has_negative_longitude_speed() {
    // 2026-03-05 is inside a Mercury retrograde period. Horizons ObsEcLon for
    // Mercury runs 350.0906 deg on 2026-03-04 and 348.3174 deg on 2026-03-06,
    // so longitude is decreasing across this instant.
    let p = Siderust
        .position(Body::Mercury, utc(2026, 3, 5, 12, 0))
        .unwrap();
    assert!(
        p.longitude_speed < 0.0,
        "expected retrograde motion, got {} deg/day",
        p.longitude_speed
    );
}

#[test]
fn direct_mercury_has_positive_longitude_speed() {
    // 2026-02-20 is still direct: Horizons ObsEcLon runs 349.4276 deg on
    // 2026-02-20 and 351.0763 deg on 2026-02-22. This is the companion to the
    // retrograde case: a sign error would otherwise pass one test and fail the
    // other only by luck.
    let p = Siderust
        .position(Body::Mercury, utc(2026, 2, 20, 12, 0))
        .unwrap();
    assert!(
        p.longitude_speed > 0.0,
        "expected direct motion, got {} deg/day",
        p.longitude_speed
    );
}
