//! The sky's colours, computed from the sun's altitude.
//!
//! Five gradient stops are interpolated between named altitude anchors in
//! Oklab (not sRGB, which bands and muddies through the twilight hue shift).
//! Text contrast then wins over sky fidelity: the text colour is pushed away
//! from the stops until it clears WCAG AA against every stop, and only if the
//! most extreme text still cannot, the offending stops are moved.

/// Minimum contrast for text (WCAG AA for normal-size text).
///
/// Both [`Palette::text`] and [`Palette::muted`] must clear this. The template
/// puts `muted` on the planetary-hour line, the location line, every column
/// header and every collapsed row label, none of which is WCAG large text
/// (which needs 24px, or 18.66px bold), so a large-text floor of 3.0 would be
/// a contrast failure on most of the page. The quiet tier is carried by
/// typography instead — size, weight and tracking — and `muted` differs in
/// colour only where the sky leaves room above this floor.
const AA: f64 = 4.5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    const fn hex(v: u32) -> Rgb {
        Rgb {
            r: (v >> 16) as u8,
            g: (v >> 8) as u8,
            b: v as u8,
        }
    }

    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// Zenith first, horizon last.
    pub stops: [Rgb; 5],
    pub text: Rgb,
    pub muted: Rgb,
    pub rule: Rgb,
}

/// Sunrise on the refraction-adjusted horizon, the same constant the sunrise
/// time uses, so the two cannot disagree about when the sun is up.
const SUNRISE: f64 = skyfield::SUNRISE_ALTITUDE_DEGREES;

/// (altitude, stops). Below the first and above the last, the palette holds.
/// The sunrise anchor is deliberately near the luminance where white and black
/// text both work (relative luminance about 0.18), so the text flips there
/// without the sky having to jump.
const ANCHORS: [(f64, [Rgb; 5]); 7] = [
    // astronomical night
    (
        -18.0,
        [
            Rgb::hex(0x04060f),
            Rgb::hex(0x070b1c),
            Rgb::hex(0x0b1230),
            Rgb::hex(0x101a42),
            Rgb::hex(0x172352),
        ],
    ),
    // nautical
    (
        -12.0,
        [
            Rgb::hex(0x070c22),
            Rgb::hex(0x0f1a3d),
            Rgb::hex(0x1c2a5a),
            Rgb::hex(0x2f3b78),
            Rgb::hex(0x4a4a86),
        ],
    ),
    // civil
    (
        -6.0,
        [
            Rgb::hex(0x2a3770),
            Rgb::hex(0x3d4a88),
            Rgb::hex(0x5a5598),
            Rgb::hex(0x7d4f88),
            Rgb::hex(0xa9566b),
        ],
    ),
    // sunrise
    (
        SUNRISE,
        [
            Rgb::hex(0x6272ab),
            Rgb::hex(0x6c70aa),
            Rgb::hex(0x8470a0),
            Rgb::hex(0xa8665e),
            Rgb::hex(0xb0603e),
        ],
    ),
    // low sun
    (
        6.0,
        [
            Rgb::hex(0x4f86d0),
            Rgb::hex(0x6a98d6),
            Rgb::hex(0x8fb0d8),
            Rgb::hex(0xd9b99a),
            Rgb::hex(0xf0c890),
        ],
    ),
    // sun well up
    (
        15.0,
        [
            Rgb::hex(0x3f84d8),
            Rgb::hex(0x5a9be0),
            Rgb::hex(0x7fb2e8),
            Rgb::hex(0xa8cdf0),
            Rgb::hex(0xcfe3f5),
        ],
    ),
    // high sun
    (
        40.0,
        [
            Rgb::hex(0x2f78d2),
            Rgb::hex(0x4a90de),
            Rgb::hex(0x6ba8e8),
            Rgb::hex(0x8fc0ef),
            Rgb::hex(0xb5d7f4),
        ],
    ),
];

// ---- Oklab ----------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct Lab {
    l: f64,
    a: f64,
    b: f64,
}

fn to_linear(c: u8) -> f64 {
    let c = f64::from(c) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn from_linear(c: f64) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round() as u8
}

fn to_lab(c: Rgb) -> Lab {
    let (r, g, b) = (to_linear(c.r), to_linear(c.g), to_linear(c.b));
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    Lab {
        l: 0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
        a: 1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
        b: 0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
    }
}

fn from_lab(c: Lab) -> Rgb {
    let l = (c.l + 0.396_337_777_4 * c.a + 0.215_803_757_3 * c.b).powi(3);
    let m = (c.l - 0.105_561_345_8 * c.a - 0.063_854_172_8 * c.b).powi(3);
    let s = (c.l - 0.089_484_177_5 * c.a - 1.291_485_548_0 * c.b).powi(3);
    Rgb {
        r: from_linear(4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s),
        g: from_linear(-1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s),
        b: from_linear(-0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s),
    }
}

fn mix(a: Lab, b: Lab, t: f64) -> Lab {
    Lab {
        l: a.l + (b.l - a.l) * t,
        a: a.a + (b.a - a.a) * t,
        b: a.b + (b.b - a.b) * t,
    }
}

// ---- WCAG -----------------------------------------------------------------

fn luminance(c: Rgb) -> f64 {
    0.2126 * to_linear(c.r) + 0.7152 * to_linear(c.g) + 0.0722 * to_linear(c.b)
}

/// WCAG contrast ratio, 1.0 to 21.0.
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

fn min_contrast(c: Rgb, stops: &[Rgb; 5]) -> f64 {
    stops
        .iter()
        .map(|&s| contrast_ratio(c, s))
        .fold(f64::INFINITY, f64::min)
}

// ---- palette --------------------------------------------------------------

fn interpolated_stops(alt: f64) -> [Rgb; 5] {
    let first = &ANCHORS[0];
    let last = &ANCHORS[ANCHORS.len() - 1];
    if alt <= first.0 {
        return first.1;
    }
    if alt >= last.0 {
        return last.1;
    }
    let i = ANCHORS.iter().rposition(|a| a.0 <= alt).unwrap_or(0);
    let (lo, hi) = (&ANCHORS[i], &ANCHORS[i + 1]);
    let t = (alt - lo.0) / (hi.0 - lo.0);
    let mut out = lo.1;
    for (k, o) in out.iter_mut().enumerate() {
        *o = from_lab(mix(to_lab(lo.1[k]), to_lab(hi.1[k]), t));
    }
    out
}

/// Hard bound on every search loop below. The lightness range is 1.0 and the
/// step 0.005, so a search heading the right way needs at most 200 steps; this
/// runs on the request path, so a search that cannot finish must stop anyway.
const MAX_STEPS: usize = 400;

/// Pushes `start` toward `target_l` in steps until it clears `floor` against
/// every stop. `None` if it never does within [`MAX_STEPS`].
fn push_text(start: Lab, target_l: f64, stops: &[Rgb; 5], floor: f64) -> Option<Rgb> {
    let mut c = from_lab(start);
    let mut l = start.l;
    let step = if target_l > l { 0.005 } else { -0.005 };
    for _ in 0..MAX_STEPS {
        if min_contrast(c, stops) >= floor {
            return Some(c);
        }
        if (l - target_l).abs() <= 0.005 {
            break;
        }
        l += step;
        c = from_lab(Lab { l, ..start });
    }
    (min_contrast(c, stops) >= floor).then_some(c)
}

/// Pure black or pure white, whichever scores better against the stops.
fn best_extreme(stops: &[Rgb; 5]) -> Rgb {
    let (black, white) = (Rgb::hex(0x000000), Rgb::hex(0xffffff));
    if min_contrast(black, stops) >= min_contrast(white, stops) {
        black
    } else {
        white
    }
}

pub fn palette_for(solar_altitude_degrees: f64) -> Palette {
    palette_checked(solar_altitude_degrees).0
}

/// The palette, and whether any search hit its step cap and fell back. A true
/// here means the search degenerated; the palette is still safe to use.
fn palette_checked(solar_altitude_degrees: f64) -> (Palette, bool) {
    let mut capped = false;
    let alt = if solar_altitude_degrees.is_nan() {
        0.0
    } else {
        solar_altitude_degrees
    };
    let mut stops = interpolated_stops(alt);

    // Whichever extreme scores better against the sky sets the polarity, so a
    // stop is moved only when even the better one fails.
    let dark_text = best_extreme(&stops) == Rgb::hex(0x000000);
    let (base_l, extreme_l) = if dark_text { (0.25, 0.0) } else { (0.95, 1.0) };
    let neutral = |l: f64| Lab { l, a: 0.0, b: 0.0 };

    // Text first. If even pure black/white fails somewhere, move that stop
    // away from the text instead, a little at a time.
    let extreme = from_lab(neutral(extreme_l));
    for s in stops.iter_mut() {
        let mut lab = to_lab(*s);
        let mut steps = 0;
        while contrast_ratio(extreme, *s) < AA {
            if steps == MAX_STEPS {
                capped = true;
                break;
            }
            steps += 1;
            lab.l += if dark_text { 0.005 } else { -0.005 };
            *s = from_lab(lab);
        }
    }
    let text = push_text(neutral(base_l), extreme_l, &stops, AA).unwrap_or_else(|| {
        capped = true;
        best_extreme(&stops)
    });

    let mean_l = stops.iter().map(|&s| to_lab(s).l).sum::<f64>() / 5.0;
    let text_lab = to_lab(text);
    // Muted: the text eased toward the sky, as far as it can go and still
    // clear AA for normal text. Where even the first step cannot, `muted`
    // stays equal to `text` and the typography carries the tier alone; the
    // loop therefore starts at one step, never at zero, so the fallback is
    // `text` itself rather than a lossy Oklab round trip of it.
    let mut muted = text;
    for k in (1..=10).rev() {
        let cand = from_lab(mix(text_lab, neutral(mean_l), f64::from(k) * 0.04));
        if min_contrast(cand, &stops) >= AA {
            muted = cand;
            break;
        }
    }
    let rule = from_lab(mix(neutral(mean_l), text_lab, 0.25));

    let palette = Palette {
        stops,
        text,
        muted,
        rule,
    };
    (palette, capped)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel_delta(a: Rgb, b: Rgb) -> u8 {
        let d = |x: u8, y: u8| x.abs_diff(y);
        d(a.r, b.r).max(d(a.g, b.g)).max(d(a.b, b.b))
    }

    #[test]
    fn contrast_ratio_matches_known_values() {
        let black = Rgb::hex(0x000000);
        let white = Rgb::hex(0xffffff);
        assert!((contrast_ratio(black, white) - 21.0).abs() < 1e-9);
        assert!((contrast_ratio(white, white) - 1.0).abs() < 1e-9);
        let c = contrast_ratio(Rgb::hex(0x777777), white);
        assert!((c - 4.48).abs() < 0.01, "got {c}");
        assert!(c < 4.5);
    }

    #[test]
    fn text_meets_wcag_aa_against_the_sky_at_every_altitude() {
        let mut alt = -90.0;
        while alt <= 90.0 {
            let p = palette_for(alt);
            for stop in p.stops {
                assert!(
                    contrast_ratio(p.text, stop) >= 4.5,
                    "altitude {alt}: text on stop {stop:?} is {:.2}:1",
                    contrast_ratio(p.text, stop)
                );
            }
            alt += 0.5;
        }
    }

    #[test]
    fn muted_text_meets_wcag_aa_normal_text_minimum() {
        let p = palette_for(30.0);
        let got = contrast_ratio(p.muted, p.stops[0]);
        assert!(got >= AA, "muted on the zenith stop is {got:.3}:1");
    }

    /// The template puts `--sky-muted` on the planetary-hour line, the location
    /// line, every column header and every collapsed row label, all at normal
    /// weight below 24px. None of that is WCAG large text, so this sweep
    /// asserts the normal-text floor, not the large-text one.
    #[test]
    fn muted_text_meets_wcag_aa_at_every_altitude() {
        let mut worst = f64::INFINITY;
        let mut alt = -90.0;
        while alt <= 90.0 {
            let p = palette_for(alt);
            for stop in p.stops {
                let got = contrast_ratio(p.muted, stop);
                worst = worst.min(got);
                assert!(
                    got >= AA,
                    "altitude {alt}: muted on stop {stop:?} is {got:.3}:1"
                );
            }
            alt += 0.5;
        }
        println!("worst muted contrast across the sweep: {worst:.4}:1");
    }

    /// The quiet tier is a colour difference only where the sky leaves room
    /// above AA; elsewhere `muted` is `text` and the typography carries it
    /// alone. Both halves must actually occur, or one of the two mechanisms is
    /// untested: a palette that never eased would pass the sweep above while
    /// silently abolishing the tier.
    #[test]
    fn muted_eases_away_from_text_where_the_sky_has_room_and_never_otherwise() {
        let (mut eased, mut coincident) = (0, 0);
        let mut alt = -90.0;
        while alt <= 90.0 {
            let p = palette_for(alt);
            if p.muted == p.text {
                coincident += 1;
            } else {
                eased += 1;
                assert!(
                    min_contrast(p.muted, &p.stops) < min_contrast(p.text, &p.stops),
                    "altitude {alt}: eased muted should sit closer to the sky"
                );
            }
            alt += 0.5;
        }
        println!(
            "muted differs from text at {eased} of {} altitudes",
            eased + coincident
        );
        assert!(eased > 100, "eased at only {eased} altitudes");
        assert!(coincident > 100, "coincided at only {coincident} altitudes");
    }

    #[test]
    fn palette_is_continuous_across_altitude() {
        for alt in -20..20 {
            let a = palette_for(alt as f64);
            let b = palette_for(alt as f64 + 1.0);
            for i in 0..5 {
                assert!(channel_delta(a.stops[i], b.stops[i]) < 24, "band at {alt}");
            }
        }
    }

    #[test]
    fn night_is_darker_than_day() {
        assert!(luminance(palette_for(-30.0).stops[0]) < luminance(palette_for(45.0).stops[0]));
    }

    #[test]
    fn night_gets_light_text_and_day_gets_dark_text() {
        assert!(luminance(palette_for(-30.0).text) > 0.5);
        assert!(luminance(palette_for(45.0).text) < 0.2);
    }

    #[test]
    fn palette_varies_with_altitude() {
        assert_ne!(palette_for(-30.0).stops, palette_for(-9.0).stops);
        assert_ne!(palette_for(-9.0).stops, palette_for(3.0).stops);
        assert_ne!(palette_for(3.0).stops, palette_for(30.0).stops);
    }

    #[test]
    fn stops_are_interpolated_in_oklab_not_srgb() {
        // Midway between the nautical (-12) and civil (-6) anchors the horizon
        // stop runs #4a4a86 -> #a9566b. Averaging in sRGB would give
        // (122, 80, 120); Oklab gives (122, 83, 122).
        let mid = palette_for(-9.0).stops[4];
        assert_eq!((mid.r, mid.g, mid.b), (122, 83, 122));
    }

    /// Where the sky has room, the colour tier is real. At night a light text
    /// has headroom above AA, so `muted` eases toward the sky; by day it does
    /// not, and the two coincide (see
    /// `muted_eases_away_from_text_where_the_sky_has_room_and_never_otherwise`).
    #[test]
    fn muted_text_is_quieter_than_body_text_where_the_sky_allows_it() {
        let p = palette_for(-30.0);
        assert_ne!(p.muted, p.text, "night has room for a quieter colour");
        assert!(contrast_ratio(p.muted, p.stops[0]) < contrast_ratio(p.text, p.stops[0]));
    }

    #[test]
    fn nan_altitude_does_not_panic() {
        let _ = palette_for(f64::NAN);
    }

    #[test]
    fn no_search_hits_its_step_cap_across_the_sweep() {
        let mut alt = -90.0;
        while alt <= 90.0 {
            assert!(!palette_checked(alt).1, "search degenerated at {alt}");
            alt += 0.5;
        }
    }

    #[test]
    fn text_flips_at_sunrise_and_both_sides_clear_aa() {
        // The flip is unavoidable: past the luminance where light text stops
        // clearing 4.5:1 the text must swap. Smoothing it would fail contrast.
        let flips: Vec<f64> = (-40..=8)
            .map(|i| f64::from(i) * 0.25 - 2.0)
            .filter(|&a| {
                let (x, y) = (palette_for(a), palette_for(a + 0.25));
                (luminance(x.text) > 0.5) != (luminance(y.text) > 0.5)
            })
            .collect();
        assert_eq!(flips.len(), 1, "exactly one flip, got {flips:?}");
        let a = flips[0];
        assert!((-3.0..=0.0).contains(&a), "flip at {a}");
        let (before, after) = (palette_for(a), palette_for(a + 0.25));
        assert!(luminance(before.text) > 0.5 && luminance(after.text) < 0.5);
        for p in [before, after] {
            for stop in p.stops {
                assert!(contrast_ratio(p.text, stop) >= 4.5);
            }
        }
    }

    #[test]
    fn contrast_ratio_weights_channels_correctly() {
        // Greys cannot detect swapped channel weights; pure red and blue can.
        let white = Rgb::hex(0xffffff);
        let red = contrast_ratio(Rgb::hex(0xff0000), white);
        let blue = contrast_ratio(Rgb::hex(0x0000ff), white);
        let green = contrast_ratio(Rgb::hex(0x00ff00), white);
        assert!((red - 3.998).abs() < 0.005, "red {red}");
        assert!((blue - 8.592).abs() < 0.005, "blue {blue}");
        assert!((green - 1.372).abs() < 0.005, "green {green}");
    }

    #[test]
    fn best_extreme_picks_the_side_that_reads_better() {
        let dark = [Rgb::hex(0x04060f); 5];
        let light = [Rgb::hex(0xdbe9f5); 5];
        assert_eq!(best_extreme(&dark), Rgb::hex(0xffffff));
        assert_eq!(best_extreme(&light), Rgb::hex(0x000000));
    }

    #[test]
    fn push_text_gives_up_when_the_floor_is_unreachable() {
        let mid = [Rgb::hex(0x767676); 5];
        let start = Lab {
            l: 0.5,
            a: 0.0,
            b: 0.0,
        };
        assert_eq!(push_text(start, 0.0, &mid, 21.0), None);
        // and succeeds when it can
        let dark = [Rgb::hex(0x04060f); 5];
        let got = push_text(
            Lab {
                l: 0.5,
                a: 0.0,
                b: 0.0,
            },
            1.0,
            &dark,
            AA,
        )
        .unwrap();
        assert!(min_contrast(got, &dark) >= AA);
    }

    #[test]
    fn hex_is_css_ready() {
        assert_eq!(
            Rgb {
                r: 1,
                g: 171,
                b: 255
            }
            .to_hex(),
            "#01abff"
        );
    }
}
