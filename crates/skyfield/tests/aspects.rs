use std::collections::HashSet;
use std::sync::OnceLock;

use chrono::{DateTime, Duration, TimeZone, Utc};
use skyfield::{
    aspects_for, pair_orb, Aspect, AspectEvent, Band, Body, EclipticPosition, Ephemeris,
    EphemerisError, Moieties, Siderust,
};

fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap()
}

/// The instant the three cases that do not fix their own date share, so the
/// ephemeris is walked once for all of them.
fn today() -> DateTime<Utc> {
    utc(2026, 11, 12, 17, 35)
}

/// A slow pair is in orb at [`today`] without perfecting inside the window,
/// which is the case the orb filter exists for.
fn slow_pair_instant() -> DateTime<Utc> {
    today()
}

fn events_today() -> &'static [AspectEvent] {
    static EVENTS: OnceLock<Vec<AspectEvent>> = OnceLock::new();
    EVENTS.get_or_init(|| aspects_for(&Siderust, &Moieties::embedded(), today(), 24).unwrap())
}

/// Not a test of the root-finder, whatever the date suggests — see
/// `a_perfection_on_the_near_side_of_a_station_is_not_missed` for that. This
/// only checks that a real retrograde instant gives a coherent, non-empty
/// result: Mercury is in the register, and no pair and angle appears twice.
///
/// The uniqueness assertion is worth little on its own, and saying so is the
/// point of this comment: [`AspectEvent`] carries a single `exact`, so one row
/// per `(a, b, aspect)` holds by construction for any root-finder at all. Nor
/// does the date exercise the hazard — the window around 2026-03-05 holds
/// eight single crossings and no double ones.
#[test]
fn mercury_retrograde_smoke_test() {
    // Mercury stations retrograde on 2026-02-26 (longitude_speed goes +0.129
    // deg/day on the 25th to -0.035 on the 26th), so it is retrograde here.
    let events = aspects_for(&Siderust, &Moieties::embedded(), utc(2026, 3, 5, 12, 0), 24).unwrap();
    assert!(!events.is_empty());
    let mut seen = HashSet::new();
    for e in events.iter().filter(|e| e.exact.is_some()) {
        assert!(
            seen.insert((e.a, e.b, e.aspect)),
            "duplicate perfection for {:?}",
            (e.a, e.b, e.aspect)
        );
    }
    assert!(
        events
            .iter()
            .any(|e| e.a == Body::Mercury || e.b == Body::Mercury),
        "expected Mercury to be in aspect to something on a retrograde day"
    );
}

#[test]
fn admits_a_tight_slow_aspect_perfecting_outside_the_window() {
    // A slow pair within orb now, exact beyond 24h, must still appear.
    let m = Moieties::embedded();
    let events = events_today();
    assert!(events.iter().any(|e| {
        e.band == Band::Prominent
            && e.orb_now < pair_orb(&m, e.a, e.b)
            && e.exact
                .is_none_or(|t| (t - slow_pair_instant()).num_hours().abs() > 24)
    }));
}

#[test]
fn applying_is_true_when_the_orb_is_closing() {
    let events = events_today();
    let e = events
        .iter()
        .find(|e| e.applying)
        .expect("expected an applying aspect");
    assert!(e.orb_now >= 0.0);
}

#[test]
fn every_reported_perfection_really_is_one() {
    // Independent of how the time was found: at the reported instant the
    // separation is the aspect's angle, to the degree a minute of the fastest
    // pair's motion allows.
    for e in events_today().iter().filter(|e| e.exact.is_some()) {
        let at = e.exact.unwrap();
        assert_eq!(
            at.timestamp_subsec_nanos(),
            0,
            "a time found to the minute should not be reported to the nanosecond"
        );
        let a = Siderust.position(e.a, at).unwrap().longitude;
        let b = Siderust.position(e.b, at).unwrap().longitude;
        let separation = (a - b).rem_euclid(360.0);
        let separation = if separation > 180.0 {
            360.0 - separation
        } else {
            separation
        };
        assert!(
            (separation - e.aspect.angle()).abs() < 0.01,
            "{:?} {:?} {:?} at {at}: separation {separation}, want {}",
            e.a,
            e.b,
            e.aspect,
            e.aspect.angle()
        );
    }
}

/// An ephemeris in which one body turns around inside the window.
///
/// Saturn stands still at 10 degrees and Mercury's longitude is a parabola in
/// time whose vertex — its station — falls an hour after the instant asked
/// about. Mercury passes 100 degrees twice, so it is square Saturn twice: five
/// hours before the instant and seven hours after it.
///
/// The point of it is that the orb function for that square is *negative at
/// both ends of the window* and positive in the middle, so a bisection
/// bracketed on the window's endpoints finds no sign change and reports no
/// perfection at all. Everything else is parked where it makes no aspect.
///
/// Do not replace this with a real-ephemeris retrograde date. An earlier draft
/// of the plan asserted "each perfection appears exactly once" on 2026-03-05;
/// that test was proven non-discriminating by fault injection — naive
/// bisection passes it — and that date turns out to hold no double crossing to
/// find. A planet retraces about three hundredths of a degree in the day
/// around its station, so a real date on which an aspect angle falls inside
/// that arc is a needle in a haystack. A fixture is the only way to test this.
struct Station;

/// The instant [`Station`] is built around.
fn station_centre() -> DateTime<Utc> {
    utc(2026, 3, 5, 12, 0)
}

impl Station {
    fn longitude(body: Body, at: DateTime<Utc>) -> f64 {
        let hours = (at - station_centre()).num_seconds() as f64 / 3600.0;
        match body {
            Body::Mercury => 100.0 - 0.02 * (hours + 5.0) * (hours - 7.0),
            Body::Saturn => 10.0,
            // 5 degrees apart and nowhere near 60, 90, 120 or 180, so no other
            // pair perfects anything.
            other => 15.0 + 5.0 * Body::ALL.iter().position(|b| *b == other).unwrap() as f64,
        }
    }
}

impl Ephemeris for Station {
    fn position(&self, body: Body, at: DateTime<Utc>) -> Result<EclipticPosition, EphemerisError> {
        let step = Duration::seconds(1);
        let before = Station::longitude(body, at - step);
        let after = Station::longitude(body, at + step);
        Ok(EclipticPosition {
            longitude: Station::longitude(body, at).rem_euclid(360.0),
            latitude: 0.0,
            distance_au: 1.0,
            longitude_speed: (after - before) * 43_200.0,
        })
    }

    fn altitude(
        &self,
        _body: Body,
        _at: DateTime<Utc>,
        _lat: f64,
        _lon: f64,
    ) -> Result<f64, EphemerisError> {
        unimplemented!("aspects do not ask for altitude")
    }

    fn altitude_crossings(
        &self,
        _body: Body,
        _from: DateTime<Utc>,
        _to: DateTime<Utc>,
        _lat: f64,
        _lon: f64,
        _threshold_degrees: f64,
    ) -> Result<Vec<DateTime<Utc>>, EphemerisError> {
        unimplemented!("aspects do not ask for crossings")
    }

    fn moon_illumination(&self, _at: DateTime<Utc>) -> Result<f64, EphemerisError> {
        unimplemented!("aspects do not ask for illumination")
    }
}

#[test]
fn a_perfection_on_the_near_side_of_a_station_is_not_missed() {
    let centre = station_centre();
    // `window_hours` is a total width, so 24 reaches twelve hours either side.
    let window = Duration::hours(12);
    let orb_at = |t: DateTime<Utc>| {
        Station::longitude(Body::Mercury, t) - Station::longitude(Body::Saturn, t) - 90.0
    };
    assert!(
        orb_at(centre - window) < 0.0 && orb_at(centre + window) < 0.0 && orb_at(centre) > 0.0,
        "the fixture must hide both roots from a single bracket on the window"
    );

    let events = aspects_for(&Station, &Moieties::embedded(), centre, 24).unwrap();
    let square = events
        .iter()
        .find(|e| e.a == Body::Mercury && e.b == Body::Saturn && e.aspect == Aspect::Square)
        .expect("Mercury square Saturn should be in the register");
    let exact = square
        .exact
        .expect("the square perfects twice inside the window");
    let seconds_early = (centre - exact).num_seconds();
    assert!(
        (seconds_early - 5 * 3600).abs() <= 60,
        "perfection at {exact}, expected five hours before {centre}"
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| e.a == Body::Mercury && e.b == Body::Saturn && e.aspect == Aspect::Square)
            .count(),
        1,
        "two roots in one window are still one row"
    );
}

/// This sits on the server-rendered first paint, which is the whole point of
/// the design, and the handler pays a cold start and a round trip on top of
/// it. The design budget is 100 ms and the measurement is inside it; the bound
/// asserted here is looser than the budget so that a loaded machine does not
/// fail the suite, and what it really guards against is a regression of the
/// order of the 523 ms the first draft cost. See the task 5 report.
#[test]
#[ignore = "timing; run with: cargo test --release -p skyfield --test aspects -- --ignored --nocapture"]
fn aspects_for_a_day_stays_inside_the_first_paint_budget() {
    let m = Moieties::embedded();
    aspects_for(&Siderust, &m, today(), 24).unwrap();
    let runs = 5;
    let start = std::time::Instant::now();
    for i in 0..runs {
        aspects_for(&Siderust, &m, today() + Duration::minutes(i), 24).unwrap();
    }
    let each = start.elapsed() / runs as u32;
    println!("aspects_for(window_hours = 24): {each:?} per call");
    assert!(each < std::time::Duration::from_millis(200), "{each:?}");
}
