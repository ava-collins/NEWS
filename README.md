# Sky page

A single page that shows the sky as an astrologer reads it, for wherever you
are and whenever you load it: the day's ruler, the planetary hour, the
positions of the ten bodies with their aspects, the Moon's phase, and a
palette that follows the Sun's real altitude. The page is rendered on the
server, so it is complete with JavaScript disabled; a small React island only
keeps the clock moving.

## The ephemeris is computed here

The service does not call an astrology API or proxy anyone's ephemeris. The
`skyfield` crate computes positions itself, on the server, per request, using
[`siderust`](https://crates.io/crates/siderust) for the underlying theories
(VSOP87 for the planets, ELP2000-82B for the Moon, Meeus/Williams for Pluto)
and adding the astrological layer on top: zodiac signs, aspects with orbs
(`moieties.toml`), planetary rulers and hours, rise and set.

### Conventions

- **Tropical** zodiac: signs begin at the March equinox of date, not at a
  fixed star.
- **Geocentric**: positions are seen from the Earth's centre.
- **Apparent**: corrected for light time and annual aberration.
- **True obliquity**: nutation is applied, so longitudes are on the true
  equinox and ecliptic of date.

## Accuracy is asserted, not claimed

`crates/skyfield/tests/horizons.rs` compares every body's apparent geocentric
ecliptic longitude and latitude against [JPL
Horizons](https://ssd.jpl.nasa.gov/horizons/) at seven instants between 1990
and 2030, in CI, with a tolerance per body. Observed worst-case longitude
error, in arcseconds:

| Body    | Worst error | Tolerance |
|---------|------------:|----------:|
| Sun     | 0.01″       | 1.0″      |
| Moon    | 0.28″       | 1.0″      |
| Mercury | 0.03″       | 1.0″      |
| Venus   | 0.02″       | 1.0″      |
| Mars    | 0.03″       | 1.0″      |
| Jupiter | 0.24″       | 1.0″      |
| Saturn  | 0.28″       | 1.0″      |
| Uranus  | 1.48″       | 3.0″      |
| Neptune | 1.50″       | 3.0″      |
| Pluto   | 0.57″       | 1.5″      |

The worst of all is Neptune at 1.50″. The plan began with placeholder
tolerances of 60″ and 300″; they were tightened to 1.0″, 1.5″ and 3.0″ once
the real errors were measured, because a tolerance that loose would pass a
dropped nutation or aberration step (15-21″) without complaint. Latitude
errors are smaller still (worst 0.21″, Pluto). Each tolerance is measured
against deliberately broken pipelines (nutation, aberration, light time and the
geocentric conversion dropped in turn), which all land far outside it.

Altitudes, which drive sunrise, sunset and the planetary hours, are checked
separately against Horizons (`altitude.rs`). The Sun agrees to 24″. The Moon's
altitude does **not** agree well: errors reach 1.27 degrees, from a cause inside
`siderust` that is not yet diagnosed, so its test is a regression bound rather
than an accuracy claim, and the page shows no moonrise or moonset time. The
accuracy figures above are for ecliptic positions only.

## Supported date range: 1961-01-04 to 2033-08-29

The page answers for instants from 1961-01-04 up to, but not including,
2033-08-29. Outside that it returns `503` with a plain explanation and is never
cached. This is three days inside the engine's own range, which is
1961-01-01 to 2033-09-01: composing a sky also looks up sunrise and sunset on
the neighbouring dates, and those lookups would otherwise leave the engine's
range and report the wrong instant. An instant between the two ranges is one the
engine could compute but the page refuses on purpose, not a bug.

The engine's lower bound is when UTC begins. Its upper bound is not an
astronomical limit (the theories reach to 2099 and beyond) but `siderust`'s
compiled ΔT prediction horizon (2033-10-01 in the current release):
converting to UT1, which the altitude path needs, uses ΔT, and past
its horizon the backend **panics** rather than extrapolating. That is why the
range is enforced rather than advisory.

Two tests guard the end of the range. One ties the constant to the horizon the
backend reports, so a `siderust` upgrade fails loudly. The other is a deadline
alarm: it fails once the end of the range is within twelve months of the
current date, with a message saying to bump `siderust`. It depends on the
clock on purpose.

## Privacy

The only visitor data kept is CloudFront's access log, which includes IP
addresses. Nothing processes it: the stack has no schedule, no Athena or Glue
and no bucket notification, and a test keeps it that way. No cookies, no third
parties. How long the log is kept, and exactly what it holds, is stated once,
at `/privacy`, which is the version visitors read and which the page links to
from the line that says where it thinks you are. The server's own logs hold
errors and configuration warnings only.

## Layout

- `crates/skyfield`: the ephemeris, zodiac, aspects, hours and palette inputs.
- `crates/server`: the axum router and askama template; runs on Lambda.
- `web`: the React island and Vite build.
- `infra`: the CDK stack (CloudFront, Lambda Function URL, S3 assets).

## Development

```sh
cargo test
npm ci
npm test --workspaces
npm run build --workspace web
WEB_DIST=web/dist cargo run -p server   # serves locally
```

## Deploying

```sh
cargo lambda build --release --arm64 -p server
npm run build --workspace web
cd infra && npx cdk synth    # inspect first
npx cdk deploy
```

`cdk synth` fails if either build output is missing, rather than packaging a
placeholder.

## Planning docs

The design docs, implementation plans and decision record for this project
live in the Obsidian vault at `/Users/ava/code/code_vault/code/NEWS`, not in
this repository. Their history here ends at f2119f1.

## Licence

AGPL-3.0-only.
