//! Aspects: which bodies are making which angles to each other, and when each
//! one perfects.
//!
//! The orb for a pair is the sum of the two bodies' moieties and does not
//! depend on which angle they are making, so every orb in here is read from
//! the [`Moieties`] table the caller supplies rather than written down.
//!
//! # Finding the moment an aspect perfects
//!
//! The quantity that matters is the *signed orb*: how far the pair's longitude
//! difference is from the difference the aspect wants, reduced to
//! `(-180, 180]`. An aspect perfects where that function crosses zero.
//!
//! It is tempting to bisect it over the window. That is wrong. A planet within
//! days of a station reverses direction, and the function then turns around
//! inside the window: it can cross zero twice, in which case it has the same
//! sign at both ends of the window and a bisection bracketed there finds no
//! crossing at all. So the window is sampled on a fixed grid instead, each
//! adjacent pair of samples that straddles zero is a bracket, and each bracket
//! is refined by bisection — which is sound, because a bracket half an hour
//! wide holds the function's sign at both ends by construction.

use chrono::{DateTime, Duration, Timelike, Utc};
use serde::Serialize;

use crate::bodies::{Body, Moieties};
use crate::engine::{
    is_supported, EclipticPosition, Ephemeris, EphemerisError, SUPPORTED_FROM, SUPPORTED_UNTIL,
};

/// How finely the window is sampled when looking for perfections, in minutes.
///
/// The fastest pair there is — the Moon against a retrograde planet — closes
/// at under 17 degrees a day, so half an hour moves it by about a third of a
/// degree. Two neighbouring samples therefore straddle a crossing rather than
/// stepping over it, unless the function crosses and recrosses within the
/// step, which takes a station falling inside that same half hour.
const GRID_STEP_MINUTES: i64 = 30;

/// How closely a bracketed perfection is pinned down, in minutes.
///
/// The page shows times to the minute, so there is nothing to gain below it.
const PERFECTION_PRECISION_MINUTES: i64 = 1;

/// The largest spread of signed orb, in degrees, that a sign change between
/// neighbouring samples may show and still be a crossing.
///
/// The signed orb is reduced to `(-180, 180]`, so a pair drifting past the far
/// side of the circle takes it from just under +180 to just over -180. That is
/// the representation wrapping, not a crossing. A real bracket has both
/// samples within one step's worth of motion of zero — a third of a degree at
/// the very fastest — so the two cases are nowhere near each other and the
/// threshold between them is not delicate.
const MAX_BRACKET_DEGREES: f64 = 90.0;

/// One of the five major aspects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum Aspect {
    /// Same longitude, 0 degrees.
    Conjunction,
    /// 60 degrees.
    Sextile,
    /// 90 degrees.
    Square,
    /// 120 degrees.
    Trine,
    /// 180 degrees.
    Opposition,
}

/// Which register an event belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum Band {
    /// Everything not involving the Moon.
    Prominent,
    /// Any pair including the Moon.
    Lunar,
}

/// One aspect between two bodies.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AspectEvent {
    /// The earlier of the two bodies in [`Body::ALL`] order.
    pub a: Body,
    /// The later of the two bodies in [`Body::ALL`] order.
    pub b: Body,
    /// The angle they are making.
    pub aspect: Aspect,
    /// When it perfects, if it perfects inside the window.
    pub exact: Option<DateTime<Utc>>,
    /// Absolute degrees from exact.
    pub orb_now: f64,
    /// True when the orb is closing.
    pub applying: bool,
    /// Which register it belongs to.
    pub band: Band,
}

impl Aspect {
    /// Every aspect, in order of angle.
    pub const ALL: [Aspect; 5] = [
        Aspect::Conjunction,
        Aspect::Sextile,
        Aspect::Square,
        Aspect::Trine,
        Aspect::Opposition,
    ];

    /// The exact angular separation, in degrees.
    pub fn angle(&self) -> f64 {
        match self {
            Aspect::Conjunction => 0.0,
            Aspect::Sextile => 60.0,
            Aspect::Square => 90.0,
            Aspect::Trine => 120.0,
            Aspect::Opposition => 180.0,
        }
    }

    /// The aspect's astrological glyph, as the plain Unicode symbol (no emoji
    /// presentation selector).
    pub fn glyph(&self) -> char {
        match self {
            Aspect::Conjunction => '\u{260C}',
            Aspect::Sextile => '\u{26B9}',
            Aspect::Square => '\u{25A1}',
            Aspect::Trine => '\u{25B3}',
            Aspect::Opposition => '\u{260D}',
        }
    }

    /// The signed longitude differences at which this aspect perfects.
    ///
    /// A sextile, square or trine perfects twice around the circle — with
    /// either body ahead — and those are two separate crossings of two
    /// separate functions, so both are searched. A conjunction and an
    /// opposition perfect at one difference only; searching both +180 and
    /// -180 for an opposition would find the same crossing twice and report
    /// the same perfection twice.
    fn offsets(&self) -> &'static [f64] {
        match self {
            Aspect::Conjunction => &[0.0],
            Aspect::Sextile => &[60.0, -60.0],
            Aspect::Square => &[90.0, -90.0],
            Aspect::Trine => &[120.0, -120.0],
            Aspect::Opposition => &[180.0],
        }
    }
}

/// The orb for a pair: the sum of the two bodies' moieties.
pub fn pair_orb(m: &Moieties, a: Body, b: Body) -> f64 {
    m.for_body(a) + m.for_body(b)
}

/// The orb for a pair making `aspect`, which is the pair's orb: the aspect
/// type does not modify it.
pub fn pair_orb_for(m: &Moieties, a: Body, b: Body, aspect: Aspect) -> f64 {
    let _ = aspect;
    pair_orb(m, a, b)
}

/// Every aspect in force at `at`.
///
/// `window_hours` is the **total width** of the window, centred on `at`: 24
/// means the twelve hours either side, not twenty-four either side. The name
/// alone does not say so, which is why this paragraph does.
///
/// An aspect is in force if it perfects inside that window, **or** if the pair
/// is within its orb right now, the orb itself counting as within. The two
/// filters answer different questions and neither subsumes the other: the
/// window says what lands today, while the orb admits a slow pair sitting a
/// degree from exact whose moment falls next week and which is doing its work
/// either way. So an aspect perfecting eighteen hours out falls outside a
/// 24-hour window and is still reported if it is tight — which is what makes
/// the narrow window safe.
///
/// Rows are ordered by band, then by when they perfect, so that the prominent
/// register comes first and the Moon's traffic after it. Strict chronological
/// ordering across both bands is given up knowingly.
///
/// A pair making the same angle twice inside the window — which takes a
/// station — is one row, carrying whichever of the two perfections falls
/// nearer `at`.
///
/// # Errors
///
/// [`EphemerisError::OutOfRange`] if `at` is outside the supported range. The
/// window itself is clamped to that range rather than refused, so asking
/// about the last day of coverage works.
pub fn aspects_for(
    eph: &impl Ephemeris,
    m: &Moieties,
    at: DateTime<Utc>,
    window_hours: i64,
) -> Result<Vec<AspectEvent>, EphemerisError> {
    if !is_supported(at) {
        return Err(EphemerisError::OutOfRange(at));
    }

    let now = positions_at(eph, at)?;
    let grid = grid_instants(at, window_hours);
    let mut longitudes = Vec::with_capacity(grid.len());
    for instant in &grid {
        let mut row = [0.0; Body::ALL.len()];
        for (index, body) in Body::ALL.iter().enumerate() {
            row[index] = eph.longitude(*body, *instant)?;
        }
        longitudes.push(row);
    }

    let mut events = Vec::new();
    let mut samples = Vec::with_capacity(grid.len());
    for (i, a) in Body::ALL.iter().enumerate() {
        for (j, b) in Body::ALL.iter().enumerate().skip(i + 1) {
            let difference = signed_degrees(now[i].longitude - now[j].longitude);
            let closing = now[i].longitude_speed - now[j].longitude_speed;
            for aspect in Aspect::ALL {
                let orb_now = (difference.abs() - aspect.angle()).abs();
                let mut exact: Option<DateTime<Utc>> = None;
                for offset in aspect.offsets() {
                    samples.clear();
                    samples.extend(grid.iter().zip(&longitudes).map(|(instant, row)| {
                        (*instant, signed_degrees(row[i] - row[j] - offset))
                    }));
                    for root in bracketed_roots(&samples, |instant| {
                        let first = eph.longitude(*a, instant)?;
                        let second = eph.longitude(*b, instant)?;
                        Ok(signed_degrees(first - second - offset))
                    })? {
                        if exact.is_none_or(|best| (root - at).abs() < (best - at).abs()) {
                            exact = Some(root);
                        }
                    }
                }
                if exact.is_none() && orb_now > pair_orb(m, *a, *b) {
                    continue;
                }
                events.push(AspectEvent {
                    a: *a,
                    b: *b,
                    aspect,
                    exact,
                    orb_now,
                    // The orb is `|difference| - angle` in absolute value, so
                    // it closes when that quantity moves towards zero: the
                    // rate of the difference, turned around when the pair is
                    // approaching from the near side, and again when the body
                    // behind is the one named second.
                    applying: (difference.abs() - aspect.angle()).signum()
                        * difference.signum()
                        * closing
                        < 0.0,
                    band: band(*a, *b),
                });
            }
        }
    }

    events.sort_by(|x, y| {
        x.band
            .cmp(&y.band)
            .then(x.exact.is_none().cmp(&y.exact.is_none()))
            .then(x.exact.cmp(&y.exact))
            .then(x.orb_now.total_cmp(&y.orb_now))
            .then(x.a.cmp(&y.a))
            .then(x.b.cmp(&y.b))
            .then(x.aspect.cmp(&y.aspect))
    });
    Ok(events)
}

/// Which register a pair belongs to. Purely structural: the Moon's traffic is
/// quieter than everything else by virtue of being the Moon's.
fn band(a: Body, b: Body) -> Band {
    if a == Body::Moon || b == Body::Moon {
        Band::Lunar
    } else {
        Band::Prominent
    }
}

/// Every body's position at one instant, in [`Body::ALL`] order.
fn positions_at(
    eph: &impl Ephemeris,
    at: DateTime<Utc>,
) -> Result<Vec<EclipticPosition>, EphemerisError> {
    Body::ALL
        .iter()
        .map(|body| eph.position(*body, at))
        .collect()
}

/// The instants the window is sampled at: every [`GRID_STEP_MINUTES`] across a
/// window `window_hours` wide centred on `at` — so half of it either side —
/// with the far end included even when the span is not a whole number of
/// steps. An odd `window_hours` splits exactly, since the half is taken in
/// minutes.
///
/// Clamped to the supported range at both ends. The grid runs past `at`, so a
/// window near the upper bound would otherwise ask the engine for instants it
/// refuses — and [`SUPPORTED_UNTIL`] is exclusive, hence the second off it.
fn grid_instants(at: DateTime<Utc>, window_hours: i64) -> Vec<DateTime<Utc>> {
    let half = Duration::try_minutes(window_hours.max(0).saturating_mul(30))
        .unwrap_or_else(|| SUPPORTED_UNTIL - SUPPORTED_FROM);
    let from = at
        .checked_sub_signed(half)
        .unwrap_or(SUPPORTED_FROM)
        .max(SUPPORTED_FROM);
    let to = at
        .checked_add_signed(half)
        .unwrap_or(SUPPORTED_UNTIL)
        .min(SUPPORTED_UNTIL - Duration::seconds(1));

    let step = Duration::minutes(GRID_STEP_MINUTES);
    let mut grid = Vec::new();
    let mut instant = from;
    while instant <= to {
        grid.push(instant);
        instant += step;
    }
    if grid.last() != Some(&to) {
        grid.push(to);
    }
    grid
}

/// Drop the sub-second part of an instant.
fn to_the_second(instant: DateTime<Utc>) -> DateTime<Utc> {
    instant.with_nanosecond(0).unwrap_or(instant)
}

/// Reduce a difference of angles in degrees to `(-180, 180]`.
fn signed_degrees(degrees: f64) -> f64 {
    let wrapped = degrees.rem_euclid(360.0);
    if wrapped > 180.0 {
        wrapped - 360.0
    } else {
        wrapped
    }
}

/// Every instant in `samples` where the sampled function crosses zero, in
/// ascending order, each crossing once.
///
/// `samples` are the signed orb on the grid; `orb_at` is the same function,
/// for re-evaluation while a bracket is narrowed. One crossing per bracket: a
/// bracket holds a sign change at its ends, bisection keeps that true of
/// whichever half it keeps, and so it converges on the one crossing it was
/// handed rather than wandering to another.
fn bracketed_roots(
    samples: &[(DateTime<Utc>, f64)],
    mut orb_at: impl FnMut(DateTime<Utc>) -> Result<f64, EphemerisError>,
) -> Result<Vec<DateTime<Utc>>, EphemerisError> {
    let mut roots = Vec::new();
    for (index, (instant, value)) in samples.iter().enumerate() {
        // A sample sitting on zero is the crossing, and is reported by the
        // sample rather than by either bracket touching it, so that it is not
        // reported twice.
        if *value == 0.0 {
            roots.push(*instant);
            continue;
        }
        let Some((next_instant, next_value)) = samples.get(index + 1) else {
            break;
        };
        if *next_value == 0.0
            || value.signum() == next_value.signum()
            || value.abs() + next_value.abs() > MAX_BRACKET_DEGREES
        {
            continue;
        }
        roots.push(refine(*instant, *value, *next_instant, &mut orb_at)?);
    }
    Ok(roots)
}

/// The crossing inside a bracket, to [`PERFECTION_PRECISION_MINUTES`].
///
/// Reported to the whole second. The bisection stops with a bracket a minute
/// wide and takes its middle, so the answer is good to about half a minute and
/// a sub-second figure on it would be a fiction.
fn refine(
    mut lower: DateTime<Utc>,
    lower_value: f64,
    mut upper: DateTime<Utc>,
    mut orb_at: impl FnMut(DateTime<Utc>) -> Result<f64, EphemerisError>,
) -> Result<DateTime<Utc>, EphemerisError> {
    let precision = Duration::minutes(PERFECTION_PRECISION_MINUTES);
    let lower_sign = lower_value.signum();
    while upper - lower > precision {
        let middle = lower + (upper - lower) / 2;
        let value = orb_at(middle)?;
        if value == 0.0 {
            return Ok(to_the_second(middle));
        }
        if value.signum() == lower_sign {
            lower = middle;
        } else {
            upper = middle;
        }
    }
    Ok(to_the_second(lower + (upper - lower) / 2))
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;
    use crate::Siderust;

    fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap()
    }

    #[test]
    fn pair_orb_is_the_sum_of_moieties() {
        let m = Moieties::embedded();
        assert_eq!(pair_orb(&m, Body::Sun, Body::Moon), 13.5);
        assert_eq!(pair_orb(&m, Body::Mercury, Body::Saturn), 8.0);
        assert_eq!(pair_orb(&m, Body::Uranus, Body::Neptune), 5.0);
    }

    #[test]
    fn pair_orb_does_not_depend_on_the_order_of_the_pair() {
        let m = Moieties::embedded();
        for a in Body::ALL {
            for b in Body::ALL {
                assert_eq!(pair_orb(&m, a, b), pair_orb(&m, b, a));
            }
        }
    }

    #[test]
    fn aspect_type_does_not_change_the_orb() {
        let m = Moieties::embedded();
        assert_eq!(
            pair_orb_for(&m, Body::Sun, Body::Moon, Aspect::Square),
            pair_orb_for(&m, Body::Sun, Body::Moon, Aspect::Trine)
        );
    }

    #[test]
    fn an_injected_table_overrides_the_embedded_one() {
        let m = Moieties::from_toml_str("sun = 1.0\nmoon = 2.0\n").unwrap();
        assert_eq!(pair_orb(&m, Body::Sun, Body::Moon), 3.0);
    }

    #[test]
    fn every_aspect_has_its_classical_angle_and_a_distinct_glyph() {
        assert_eq!(Aspect::Conjunction.angle(), 0.0);
        assert_eq!(Aspect::Sextile.angle(), 60.0);
        assert_eq!(Aspect::Square.angle(), 90.0);
        assert_eq!(Aspect::Trine.angle(), 120.0);
        assert_eq!(Aspect::Opposition.angle(), 180.0);
        let glyphs: std::collections::HashSet<char> =
            Aspect::ALL.iter().map(Aspect::glyph).collect();
        assert_eq!(glyphs.len(), Aspect::ALL.len());
    }

    #[test]
    fn an_aspect_perfects_at_plus_or_minus_its_angle_and_counts_each_once() {
        // Conjunction and opposition perfect at a single longitude difference;
        // searching both +180 and -180 would find the same root twice.
        assert_eq!(Aspect::Conjunction.offsets(), &[0.0]);
        assert_eq!(Aspect::Opposition.offsets(), &[180.0]);
        for aspect in [Aspect::Sextile, Aspect::Square, Aspect::Trine] {
            assert_eq!(aspect.offsets(), &[aspect.angle(), -aspect.angle()]);
        }
    }

    #[test]
    fn signed_degrees_lands_in_the_half_open_turn() {
        for (input, expected) in [
            (0.0, 0.0),
            (180.0, 180.0),
            (-180.0, 180.0),
            (181.0, -179.0),
            (359.0, -1.0),
            (-359.0, 1.0),
            (720.5, 0.5),
        ] {
            assert_eq!(signed_degrees(input), expected, "signed_degrees({input})");
        }
    }

    /// Samples of `f` on the 30-minute grid over `hours` either side of zero,
    /// with time measured in hours from the window's centre.
    fn synthetic_samples(hours: f64, f: impl Fn(f64) -> f64) -> Vec<(DateTime<Utc>, f64)> {
        let centre = utc(2026, 11, 12, 12, 0);
        let steps = (hours * 2.0 * 60.0 / 30.0) as i64;
        (0..=steps)
            .map(|k| {
                let minutes = -hours * 60.0 + (k * 30) as f64;
                (
                    centre + Duration::minutes(minutes as i64),
                    f(minutes / 60.0),
                )
            })
            .collect()
    }

    #[test]
    fn bracketed_roots_finds_both_sides_of_a_turning_point() {
        // The retrograde case in miniature: the orb function turns around
        // inside the window, so it is negative at both ends and positive in
        // the middle. A single bisection bracketed on the window's endpoints
        // sees no sign change at all and reports no root.
        let f = |h: f64| -0.02 * (h + 5.0) * (h - 7.0);
        let samples = synthetic_samples(24.0, f);
        assert_eq!(
            samples.first().unwrap().1.signum(),
            samples.last().unwrap().1.signum(),
            "the window's endpoints must share a sign for this to discriminate"
        );
        let centre = utc(2026, 11, 12, 12, 0);
        let roots = bracketed_roots(&samples, |t| {
            Ok(f((t - centre).num_seconds() as f64 / 3600.0))
        })
        .unwrap();
        assert_eq!(roots.len(), 2, "got {roots:?}");
        for (root, expected_hours) in roots.iter().zip([-5.0, 7.0]) {
            let offset = (*root - centre).num_seconds() as f64 / 3600.0;
            assert!(
                (offset - expected_hours).abs() < 1.0 / 60.0,
                "root at {offset} h, expected {expected_hours} h"
            );
        }
    }

    #[test]
    fn a_root_exactly_on_a_grid_point_is_reported_once() {
        let f = |h: f64| h;
        let samples = synthetic_samples(2.0, f);
        let centre = utc(2026, 11, 12, 12, 0);
        let roots = bracketed_roots(&samples, |t| {
            Ok(f((t - centre).num_seconds() as f64 / 3600.0))
        })
        .unwrap();
        assert_eq!(roots, vec![centre]);
    }

    #[test]
    fn the_jump_across_the_far_side_of_the_circle_is_not_a_root() {
        // A pair separating past the opposite point takes the orb function
        // from just under +180 to just over -180. That is a discontinuity in
        // the representation, not a crossing.
        let f = |h: f64| signed_degrees(179.9 + h * 0.1);
        let samples = synthetic_samples(4.0, f);
        let centre = utc(2026, 11, 12, 12, 0);
        assert!(samples.iter().any(|(_, v)| *v > 179.0));
        assert!(samples.iter().any(|(_, v)| *v < -179.0));
        let roots = bracketed_roots(&samples, |t| {
            Ok(f((t - centre).num_seconds() as f64 / 3600.0))
        })
        .unwrap();
        assert!(roots.is_empty(), "got {roots:?}");
    }

    #[test]
    fn an_instant_outside_the_supported_range_is_refused() {
        let outside = SUPPORTED_FROM - Duration::seconds(1);
        assert_eq!(
            aspects_for(&Siderust, &Moieties::embedded(), outside, 24),
            Err(EphemerisError::OutOfRange(outside))
        );
    }

    #[test]
    fn a_window_running_past_either_end_of_coverage_is_clamped() {
        // The grid extends both ways from `at`, so a window at either bound
        // would otherwise ask the engine for instants it refuses. A two-hour
        // window reaches an hour either side, enough to overshoot from half an
        // hour inside.
        for at in [
            SUPPORTED_FROM + Duration::minutes(30),
            SUPPORTED_UNTIL - Duration::minutes(30),
        ] {
            assert!(
                aspects_for(&Siderust, &Moieties::embedded(), at, 2).is_ok(),
                "{at} should be answerable with the window clamped"
            );
            assert!(
                grid_instants(at, 2).iter().all(|i| is_supported(*i)),
                "{at} put an unsupported instant on the grid"
            );
        }
    }

    #[test]
    fn the_window_is_a_total_width_centred_on_the_instant() {
        // 24 means the twelve hours either side. Both ends are sampled, and
        // half of an odd width still splits exactly.
        let at = utc(2026, 11, 12, 17, 35);
        let grid = grid_instants(at, 24);
        assert_eq!(*grid.first().unwrap(), at - Duration::hours(12));
        assert_eq!(*grid.last().unwrap(), at + Duration::hours(12));
        assert_eq!(grid.len(), 24 * 60 / GRID_STEP_MINUTES as usize + 1);
        let odd = grid_instants(at, 1);
        assert_eq!(*odd.first().unwrap(), at - Duration::minutes(30));
        assert_eq!(*odd.last().unwrap(), at + Duration::minutes(30));
    }

    #[test]
    fn moon_aspects_land_in_the_lunar_band_and_others_in_prominent() {
        let events = aspects_for(
            &Siderust,
            &Moieties::embedded(),
            utc(2026, 11, 12, 17, 35),
            24,
        )
        .unwrap();
        assert!(events.iter().any(|e| e.band == Band::Lunar));
        for e in &events {
            let is_lunar = e.a == Body::Moon || e.b == Body::Moon;
            assert_eq!(e.band == Band::Lunar, is_lunar);
        }
    }
}
