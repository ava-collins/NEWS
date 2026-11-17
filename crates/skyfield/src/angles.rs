//! One shared convention for signed angular differences.
//!
//! This lives on its own, rather than in whichever module needed it first,
//! because two of them do: the engine adapter differences longitudes to report
//! a rate, and the aspect search looks for the zeros of a longitude difference.
//! The branch cut is the whole point of the function, and two copies of it are
//! two places for someone to "fix" the boundary in one and not the other.

/// Reduce a difference of angles in degrees to `(-180, 180]`, so that a body
/// crossing 0 degrees does not read as a 360-degree jump.
///
/// Half-open at the top: an exact 180 degrees comes back as `+180.0`, never
/// `-180.0`. The aspect search depends on that — an opposition is searched at
/// the single offset `+180`, and a pair drifting past the far side of the
/// circle is recognised by this function jumping from just under `+180` to
/// just over `-180`.
pub(crate) fn signed_degrees(degrees: f64) -> f64 {
    let wrapped = degrees.rem_euclid(360.0);
    if wrapped > 180.0 {
        wrapped - 360.0
    } else {
        wrapped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
