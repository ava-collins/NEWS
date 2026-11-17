use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use skyfield::events::{moon_phase, solar_day, DayLength, PhaseName};
use skyfield::Siderust;

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap()
}

fn local_s(y: i32, mo: u32, d: u32, h: u32, mi: u32, sec: u32, tz: &str) -> DateTime<Utc> {
    let tz: chrono_tz::Tz = tz.parse().unwrap();
    tz.with_ymd_and_hms(y, mo, d, h, mi, sec)
        .unwrap()
        .with_timezone(&Utc)
}

fn assert_within_seconds(actual: DateTime<Utc>, expected: DateTime<Utc>, seconds: i64) {
    let diff = (actual - expected).num_seconds().abs();
    assert!(
        diff <= seconds,
        "{actual} is {diff}s from {expected}, tolerance {seconds} s"
    );
}

#[test]
fn sunrise_and_sunset_match_horizons() {
    // New York, 40.7128 N 74.0060 W, 2026-11-12: 06:39:25 / 16:40:32 local.
    //
    // Expected times are interpolated from JPL Horizons (airless apparent
    // elevation, topocentric, site -74.0060,40.7128,0) to the -0.833 degree
    // threshold, so they are an independent oracle, not engine output:
    //   sunrise: -1.080 at 11:38 UTC, -0.731 at 11:40 -> 11:39:25 UTC
    //   sunset:  -0.740 at 21:40 UTC, -1.089 at 21:42 -> 21:40:32 UTC
    // (The original brief's 06:42 / 16:38 were placeholders; Horizons puts the
    // Sun at -0.383 degrees at 06:42.)
    let d = solar_day(
        &Siderust,
        40.7128,
        -74.0060,
        date(2026, 11, 12),
        &chrono_tz::America::New_York,
    )
    .unwrap();
    let DayLength::Normal { sunrise, sunset } = d else {
        panic!("expected a normal day")
    };
    assert_within_seconds(
        sunrise,
        local_s(2026, 11, 12, 6, 39, 25, "America/New_York"),
        30,
    );
    assert_within_seconds(
        sunset,
        local_s(2026, 11, 12, 16, 40, 32, "America/New_York"),
        30,
    );
}

#[test]
fn polar_night_returns_polar_night_not_an_error() {
    // Longyearbyen, 78.22 N, midwinter: the sun never reaches -0.833 degrees.
    let d = solar_day(
        &Siderust,
        78.2232,
        15.6267,
        date(2026, 12, 21),
        &chrono_tz::Arctic::Longyearbyen,
    )
    .unwrap();
    assert_eq!(d, DayLength::PolarNight);
}

#[test]
fn polar_day_returns_polar_day() {
    let d = solar_day(
        &Siderust,
        78.2232,
        15.6267,
        date(2026, 6, 21),
        &chrono_tz::Arctic::Longyearbyen,
    )
    .unwrap();
    assert_eq!(d, DayLength::PolarDay);
}

#[test]
fn moon_illumination_matches_a_known_full_moon() {
    // 2026-01-03 10:03 UTC is a full moon.
    let p = moon_phase(&Siderust, utc(2026, 1, 3, 10, 3)).unwrap();
    assert!(p.illumination > 0.99, "got {}", p.illumination);
    assert_eq!(p.phase_name, PhaseName::Full);
}

#[test]
fn a_day_boundary_that_clips_the_pair_still_yields_sunrise_before_sunset() {
    // Lat 40.7, lon 150 E: the Sun rises about 21:00 UTC and sets about 07:00
    // UTC the next day, so for many UTC offsets the local day cuts between the
    // two crossings and one of them must be found by widening the window.
    // Whatever the offset, the answer is a rise followed by a set about ten
    // hours later (mid-November day length at this latitude).
    for offset_hours in -12..=12 {
        let name = if offset_hours == 0 {
            "UTC".to_string()
        } else {
            // Etc/GMT signs are inverted: Etc/GMT-5 is UTC+5.
            format!("Etc/GMT{:+}", -offset_hours)
        };
        let tz: chrono_tz::Tz = name.parse().unwrap();
        let d = solar_day(&Siderust, 40.7, 150.0, date(2026, 11, 12), &tz).unwrap();
        let DayLength::Normal { sunrise, sunset } = d else {
            panic!("{name}: expected a normal day, got {d:?}")
        };
        let hours = (sunset - sunrise).num_seconds() as f64 / 3600.0;
        assert!(
            (9.9..10.2).contains(&hours),
            "{name}: sunrise {sunrise}, sunset {sunset}, {hours} h"
        );
    }
}

#[test]
fn a_day_whose_midnight_is_skipped_by_dst_still_has_a_sunrise() {
    // Sao Paulo skipped local midnight on 2018-11-04 (clocks went 00:00 -> 01:00).
    let tz = chrono_tz::America::Sao_Paulo;
    let d = solar_day(&Siderust, -23.55, -46.63, date(2018, 11, 4), &tz).unwrap();
    let DayLength::Normal { sunrise, sunset } = d else {
        panic!("expected a normal day, got {d:?}")
    };
    let rise = sunrise.with_timezone(&tz);
    assert_eq!(rise.format("%Y-%m-%d").to_string(), "2018-11-04");
    assert!(
        (5..7).contains(&chrono::Timelike::hour(&rise)),
        "sunrise {rise}"
    );
    assert!(sunset > sunrise);
}

/// Minutes either side of a syzygy at which `waxing` is asserted. The Moon
/// gains about 0.5 degrees an hour on the Sun, so the old
/// folded-separation comparison (which looked an hour ahead) was wrong for the
/// last ~60 minutes before conjunction or opposition; 20 minutes sits well
/// inside that window, 60 at its edge.
const OFFSETS_MINUTES: [i64; 2] = [20, 60];

fn waxing_at(base: DateTime<Utc>, minutes: i64) -> bool {
    moon_phase(&Siderust, base + chrono::Duration::minutes(minutes))
        .unwrap()
        .waxing
}

#[test]
fn waxing_flips_at_full_moon_not_before() {
    // Full moon 2026-01-03 10:03 UTC.
    let full = utc(2026, 1, 3, 10, 3);
    for m in OFFSETS_MINUTES {
        assert!(waxing_at(full, -m), "{m} min before full must be waxing");
        assert!(!waxing_at(full, m), "{m} min after full must be waning");
    }
}

#[test]
fn waxing_flips_at_new_moon_not_before() {
    // New moon 2026-01-18 19:52 UTC.
    let new = utc(2026, 1, 18, 19, 52);
    for m in OFFSETS_MINUTES {
        assert!(!waxing_at(new, -m), "{m} min before new must be waning");
        assert!(waxing_at(new, m), "{m} min after new must be waxing");
    }
}
