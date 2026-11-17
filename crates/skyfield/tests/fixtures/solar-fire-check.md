# Solar Fire spot-check

**Status: NOT YET PERFORMED.** The positions below are this crate's own output,
laid out ready to be compared. Nothing in this file has been checked against
Solar Fire; the Solar Fire columns are deliberately blank. Do not read agreement
into it.

## Why this check exists, given the Horizons suite

`tests/horizons.rs` validates *astronomical* accuracy — it proves the positions
are where JPL says the bodies are, to about an arcsecond. It cannot validate the
*astrological* conventions, because the same wrong setting on both sides would
cancel: a fixture generated with sidereal longitudes compared against a sidereal
implementation agrees perfectly and is uniformly 24 degrees wrong.

Solar Fire is the second oracle. It is the author's own tool, configured the way
the author reads charts, so agreement with it is what makes the output
trustworthy as astrology rather than merely correct as astronomy. This step
cannot run in CI and has to be done by hand.

## Settings to use in Solar Fire

Record what was actually set, not what should have been, so a later reader can
tell a settings difference from a code defect.

| Setting | Required value | Actually used |
|---|---|---|
| Zodiac | Tropical | |
| Ayanamsa | n/a (tropical) | |
| Position type | Geocentric | |
| Apparent / true positions | Apparent (light-time and aberration applied) | |
| Obliquity | True (nutation applied) | |
| Lunar node | Mean, if shown at all | |
| Time zone of entry | UT / GMT, zero offset, no daylight saving | |

## What to compare

Cast a chart for each instant below, entered as UT, and compare the ecliptic
longitude of all ten bodies. They should agree to the arcminute.

## Failure signatures

| Disagreement | Almost certainly means |
|---|---|
| All ten off by roughly 24 degrees | The zodiac is set to sidereal, not tropical |
| The Moon alone off by up to a degree, others agree | Positions are topocentric, not geocentric |
| All ten off by up to ~17 arcseconds | Nutation is not applied on one side (mean rather than true equinox of date) |
| All ten off by roughly 20 arcseconds | Aberration is not applied on one side |
| Only the outer planets off by a few arcseconds | Expected: truncated VSOP87, within tolerance |

An arcminute is 60 arcseconds, so the last three rows are inside the agreement
this check asks for. They are listed because they are what the Horizons suite
measures, and a reader comparing the two files should know which differences
belong to which oracle.

## 2004-11-11 06:00 UT

| Body | Longitude (deg) | Sign and degree | Solar Fire | Difference |
|---|---|---|---|---|
| Sun | 229.188097 | 19°11'17" Scorpio | | |
| Moon | 211.125711 | 01°07'33" Scorpio | | |
| Mercury | 249.248196 | 09°14'54" Sagittarius | | |
| Venus | 196.086550 | 16°05'12" Libra | | |
| Mars | 210.022805 | 00°01'22" Scorpio | | |
| Jupiter | 189.752503 | 09°45'09" Libra | | |
| Saturn | 117.335054 | 27°20'06" Cancer | | |
| Uranus | 332.872219 | 02°52'20" Pisces | | |
| Neptune | 312.696203 | 12°41'46" Aquarius | | |
| Pluto | 260.866879 | 20°52'01" Sagittarius | | |

Saturn and Uranus are retrograde at this instant and Mars is within two
arcminutes of the Libra/Scorpio cusp, which makes the sign boundary and the
retrograde marks worth checking too.

## 2026-02-20 12:00 UT

| Body | Longitude (deg) | Sign and degree | Solar Fire | Difference |
|---|---|---|---|---|
| Sun | 331.854867 | 01°51'18" Pisces | | |
| Moon | 9.376496 | 09°22'35" Aries | | |
| Mercury | 349.891001 | 19°53'28" Pisces | | |
| Venus | 342.603283 | 12°36'12" Pisces | | |
| Mars | 322.046772 | 22°02'48" Aquarius | | |
| Jupiter | 105.652639 | 15°39'09" Cancer | | |
| Saturn | 0.729487 | 00°43'46" Aries | | |
| Uranus | 57.578353 | 27°34'42" Taurus | | |
| Neptune | 0.746273 | 00°44'47" Aries | | |
| Pluto | 304.294667 | 04°17'41" Aquarius | | |

Jupiter is retrograde here, and Saturn and Neptune are within a minute of arc of
each other in early Aries — a conjunction tight enough that a small convention
error would visibly change it.

## Regenerating these tables

Both instants are also in `horizons.json`, so the Horizons longitudes for them
are already on hand for a three-way comparison. The figures above come from
`Siderust.position(body, instant)`; print them with a throwaway test, converting
longitude to sign and degree as `SIGNS[floor(lon / 30)]` and `lon mod 30`.
