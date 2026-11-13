# Design: the sky page

**Date:** 2026-11-12
**Status:** approved for planning

## Intent

A single public web page that tells an anonymous visitor what the sky is doing
above them, right now, at their location.

The page is not a dashboard *about* the sky. It should read as the sky itself:
its palette is computed from the sun's real altitude at the visitor's
coordinates, so the same page looks materially different at dawn in Lisbon and
mid-afternoon in New York. A visitor should understand within a few seconds
that the page knows where and when they are.

Two things are being built at once, deliberately:

1. **The product.** The first version of an astrology site, built so that the
   intended next phase — user accounts, stored birth charts, personalised daily
   readings — is an addition rather than a rewrite.
2. **The portfolio piece.** The author has years of Node.js experience and is
   moving to Rust on the backend. The site needs to demonstrate Rust doing real
   work, not acting as glue in front of somebody else's API.

The second point drives the single most important technical decision below: the
service computes the ephemeris itself.

## Goals

- Show local date and time, derived from the visitor's IP, with no input from
  them.
- Show sunrise and sunset for their location.
- Show the current phase of the moon.
- Show the planetary ruler of the day (Mon=Moon, Tue=Mars, Wed=Mercury,
  Thu=Jupiter, Fri=Venus, Sat=Saturn, Sun=Sun), rolling over at **local
  midnight**. The traditional sunrise boundary was considered and rejected:
  before dawn it would show the previous day's ruler while the date displayed
  beside it said otherwise, and nothing on the page should contradict anything
  else on the page.
- Show the current **planetary hour** ruler beneath the day ruler. The
  daylight and night spans are divided into twelve each and assigned in
  Chaldean order; both spans come free from the sunrise/sunset calculation.
- Show the major planetary aspects perfecting in roughly the surrounding 24
  hours, with exact times.
- Count visits, including repeat visits, without degrading the first
  impression.
- Run at or near zero cost.

## Non-goals (v1)

- **No authentication, accounts, or stored birth charts.** The generic page
  only. Personalisation is the next phase and must not be half-built here.
- **No star map.** Deferred to v2 by explicit decision — see "Deferred" below.
- **No interpretive or predictive copy.** The page states what is happening.
  It does not tell the visitor what it means for them; without a birth chart
  there is no honest basis for that.
- **No database.** v1 has no persistent application state.

## Anti-goals

- A cookie-consent dialog covering the hero. The page's entire first
  impression is that the sky is already there when you arrive; a modal over it
  destroys the one thing the design is for.
- A page that renders identically regardless of where or when it is loaded.
  If the time-of-day palette and the location-specific data are not immediately
  evident, the design has failed on its own terms.
- Rust present only as a thin proxy in front of a third-party astrology API.
  That would satisfy the feature list and fail the portfolio purpose entirely.

The author's stated position on failure modes: this is a starting point and
will be iterated. Nothing here should be treated as one-shot.

## Constraints

- Rust on the backend, React on the frontend. Fixed by the author.
- Free or near-free hosting. The author already has an AWS account hosting
  other projects.
- The repository is public. This is assumed, and it is load-bearing for the
  licensing decision below. **If the repository will be private, the ephemeris
  library choice must be revisited before implementation.**
- UX research has not been done. The visual direction below was settled from
  mockups during brainstorming and is a starting point, not a researched
  conclusion.

## Decisions made

These were decided during brainstorming and should be treated as settled.

### Compute the ephemeris in-process, not via an API

Sunrise, sunset, moon phase and planetary positions are deterministic functions
of timestamp and coordinates. Computing them in Rust removes rate limits, API
keys, third-party outages and latency, and is the substance of the portfolio
claim.

**Library: `siderust`.** Pure Rust, no C FFI. Covers VSOP87 for the planets,
ELP2000-82B for the Moon, Pluto via Meeus/Williams, and — decisively — a
unified altitude/azimuth API for sun, moon and arbitrary sky directions, with
culminations, crossings, and above/below-horizon periods. That single feature
supplies sunrise/sunset, moonrise/moonset, and the solar altitude that drives
the palette. Actively maintained (v0.18.1, 31 Oct 2026).

**Licensing.** `siderust` is AGPL-3.0, as is Swiss Ephemeris and every Rust
binding to it. For a public repository this costs nothing — AGPL's network
clause requires offering source, which a portfolio project does by definition.
The alternative permissive route (`vsop87`, MIT/Apache) is heliocentric-only
and has no lunar theory, requiring the geocentric conversion and ELP2000 to be
written by hand.

**Required mitigation:** all ephemeris calls sit behind a trait boundary so the
engine can be swapped without rewriting the astrology logic.

**What that boundary does and does not buy.** It makes engine replacement
cheap. It does *not* isolate the licence: AGPL reaches the combined work at
runtime, so linking `siderust` makes the whole service AGPL however cleanly the
seam is drawn, and v1's own astrology code is AGPL either way. Genuine licence
isolation would require a process or network boundary with the engine as a
separate service — a different deployment topology, not worth adopting now. If
the project is ever productised under a proprietary licence, the options are to
buy the Swiss Ephemeris Professional licence (~CHF 750, one-time per project)
or to swap in a permissive engine behind the trait.

### Astrological conventions

Not stated in the original draft; pinned here because they define what
"correct" means and a wrong choice invalidates the whole test suite rather than
producing a small error. These are standard Western astrological practice and
should match the author's Solar Fire defaults — **worth confirming against that
install before the engine is written.**

- **Tropical** zodiac, not sidereal.
- **Geocentric** positions, not topocentric or heliocentric. This matters most
  for the Moon, where parallax reaches about a degree — sixty times the
  accuracy tolerance, so it is a correctness question, not a rounding one.
- **Apparent** positions: light-time and aberration applied.
- **True** obliquity, i.e. nutation applied.
- **Mean** lunar node, if nodes are shown at all.

### Validation

Two oracles, serving different purposes:

- **JPL Horizons** as the automated oracle. Free, authoritative, scriptable,
  and therefore usable in CI. This is the test suite.
- **Solar Fire** as a manual spot-check across a handful of dates and
  locations, confirming the astrological conventions above rather than raw
  astronomical accuracy.

**Tolerances are per-body, not a blanket arcminute.** One arcminute is
achievable for the Sun, Moon and inner planets; it is optimistic for the outer
planets under truncated VSOP87 and for Pluto under Meeus/Williams. The builder
should set a tolerance per body from observed error against Horizons and assert
against that, rather than failing the build on a figure the method cannot
deliver.

### Hosting: AWS

Chosen over Cloudflare Workers, which was the other serious candidate.
Cloudflare's free tier would have forced the Rust into WASM under a 10ms CPU
ceiling on a nightly toolchain. AWS removes that compromise.

- **Document:** server-rendered by the Rust service. Lambda returns HTML with
  the computed palette and the core sky data already inlined; React hydrates on
  top for anything interactive. This is required by the first-impression
  anti-goal — a static bundle that fetches its data shows a neutral page first,
  which is the one thing the design is built to avoid. It also gives the page
  real link previews and indexability, which matter for a URL pasted into job
  applications.
- **Static assets:** JS, CSS and fonts on S3 through CloudFront, cached hard.
  Only the document itself is dynamic.
- **Rust service:** `axum` on Lambda, arm64 (Graviton), via `lambda-http` —
  which adapts a Lambda invocation into a `tower::Service`, the interface axum
  already implements. The same code runs locally with `cargo run` and in
  production unmodified. No WASM, no nightly.
- **Invocation:** Lambda Function URL as a second CloudFront origin for
  `/api/*`. Chosen over API Gateway because Function URLs carry no charge of
  their own, whereas API Gateway's free tier expires after twelve months.
- **Cost:** Lambda's free tier (1M requests, 400,000 GB-seconds monthly) is
  Always Free and does not expire. CloudFront's (1TB egress, 10M requests) is
  likewise. Expected bill: zero to about one dollar monthly.

- **Infrastructure as code: AWS CDK, TypeScript.** Decided by the author. The
  whole stack — distribution, cache and origin request policies, bucket,
  function, function URL, log bucket and its lifecycle rule — is defined in
  CDK and is itself part of what the project demonstrates. Nothing is
  click-configured in the console.

  This makes the repository deliberately three-language: Rust for the service,
  TypeScript for the frontend, TypeScript for the infrastructure. Frontend and
  infrastructure can share a package manager and lint configuration; the Rust
  crate stays separate. The builder should decide the workspace layout early,
  since it shapes CI.

#### Caching and cost

**Use pay-as-you-go, not a flat-rate plan.** CloudFront now offers flat-rate
plans including one named "Free" at $0/month. It is worse for this project
than the pay-as-you-go free tier on both axes that matter: 1M requests and
100GB versus 10M requests and 1TB, and its feature table marks logging as not
included. Whether that excludes standard access logs or only bundled CloudWatch
ingestion was not determined — and since visit counting depends on access logs,
pay-as-you-go avoids needing to find out.

**Caching does not reduce the CloudFront bill.** CloudFront charges per viewer
request and per GB delivered, identically on a cache hit and a cache miss.
Raising the hit ratio saves nothing on CloudFront. What a hit saves is the
origin: one Lambda invocation and its compute. Origin fetches from AWS origins
carry no data transfer charge, so caching is not saving transfer either.

The practical consequence: **the cache-key rounding decision is about Lambda
invocations and latency, not about CloudFront cost.** Anyone tuning it for
CloudFront savings is optimising a number that does not move.

**Expect the document cache to do very little at launch.** The rendered HTML
varies by coordinate *and* by minute — clock, solar altitude and planetary hour
all move continuously — so its TTL must be short, on the order of 60 seconds.
At low traffic, two visitors rarely arrive inside the same minute from the same
0.1° cell, so hits will be rare. Cache the document anyway: it costs nothing
and absorbs a traffic spike. Do not build elaborate machinery around it. The
genuine caching win is static assets, which are free either way.

**Rates past the free tier**, for scale rather than for budgeting: HTTPS
requests $0.0100 per 10,000 (US/Canada/Mexico), i.e. about a dollar per
million. 1TB of transfer is roughly seven million views of a ~150KB page.

**Standard access logging is free to enable**, with no delivery charge to S3.
Only S3 storage and access are billed, which at this traffic is cents, and the
retention lifecycle rule required by the privacy section keeps it there.

**Invalidations:** 1,000 paths per month free, then charged per path.
Content-hashed asset filenames remove the need to invalidate at all.

### Geolocation: CloudFront viewer headers

CloudFront injects headers derived from the viewer's IP, enabled via an origin
request policy. The available set includes `CloudFront-Viewer-Latitude`,
`CloudFront-Viewer-Longitude`, and `CloudFront-Viewer-Time-Zone` in IANA format
(e.g. `America/New_York`), plus city, postal code and country.

No third-party geolocation API, no key, no rate limit, and the visitor's IP
never leaves the stack.

**Known gap:** per AWS documentation, the extended headers (latitude,
longitude, time zone) are applied to all requests *except* those originating
from inside the AWS network. A fallback is required — see "Left to the
builder".

### Visual direction: Horizon

Selected from three mockups (the others: a printed-ephemeris treatment, and a
circular dial).

- Full-bleed background gradient computed from the sun's actual altitude at the
  visitor's coordinates. Not a set of presets.
- A horizon rule is the layout axis. Celestial content sits above it, terrestrial
  data below.
- The day's planetary ruler leads, with its glyph at display size. The current
  planetary hour sits subordinate to it — a second, quieter glyph — so the two
  read as a hierarchy rather than competing. This was added after the mockups
  were made and has no mockup yet.
- Beneath the horizon line, an **ephemeris register** carrying the merged
  precision of the rejected direction: tabular numerals, degrees and minutes,
  exact times, no decoration.

### Aspects: weighted, not flat

The problem: slow planets rarely perfect aspects (Mercury–Jupiter oppositions
are weeks apart; outer-planet aspects years). A list of exact classical-planet
aspects is empty on most days. The Moon, moving ~13°/day, perfects something
every few hours and guarantees daily content — but a Moon trine occurring three
times a day must not sit level with an opposition occurring twice a year.

Chosen treatment: slow-planet aspects given prominence; the Moon's traffic in a
quieter secondary band below. This costs strict chronological ordering,
accepted knowingly.

**Rarity context is out of v1.** The mockup annotated the prominent aspect with
"first since June". That is deferred — see "Deferred". The weighting itself
does not depend on it: the hierarchy comes from which bodies are involved
(luminaries and fast movers versus slow), which is known from the positions
already computed. No backwards search is needed to decide what goes in which
band. Without rarity, the prominent row simply shows the exact time.

#### Orbs: by planet (moiety), not by aspect

Each body carries its own half-orb, or *moiety*. The orb for any pair is the
sum of the two bodies' moieties. The aspect type does **not** modify it — a
Sun–Moon square and a Sun–Moon trine take the same orb, while a Mercury–Saturn
aspect of either kind takes a far narrower one.

Chosen over the per-aspect alternative (conjunction 8–10°, trine 7–8°, sextile
5–6°, and so on) because it encodes the hierarchy this page is already built
around: the Moon's aspects genuinely do carry at wider separations than
Mercury's, and a scheme keyed to aspect type flattens exactly the distinction
the weighted register exists to show.

Values, derived from the traditional (Lilly) full orbs, halved:

| Body | Moiety |
|---------|--------|
| Sun | 7.5° |
| Moon | 6.0° |
| Mercury | 3.5° |
| Venus | 3.5° |
| Mars | 3.5° |
| Jupiter | 4.5° |
| Saturn | 4.5° |
| Uranus | 2.5° |
| Neptune | 2.5° |
| Pluto | 2.5° |

So Sun–Moon takes 13.5°, Mercury–Saturn 8.0°, Uranus–Neptune 5.0°. The outer
planets have no traditional moiety, never having been known to the sources
these values come from; the 2.5° assigned is a modern convention and is
deliberately tight, since their slow motion keeps them in orb for months
regardless.

These are configuration, not constants. The scheme is contested among
practitioners and the author should be able to tune it against real days
without a rebuild. If minor aspects are ever added beyond the five majors,
halve the moiety sum for those.

#### Time window and orb are separate filters

Clarifying an ambiguity in the first draft: "perfecting in the surrounding 24
hours" is a filter on *time*; an orb is a filter on *degrees*. Both apply, to
different parts of the register.

- The **24-hour window** drives the main list: what actually perfects today.
- The **orb** admits a slow aspect that is currently tight but whose exact
  moment falls outside the window. An outer-planet aspect sitting 1° from exact
  is doing its work for weeks either way, and omitting it because it perfects
  next Tuesday would misrepresent the sky.

*(This resolution is my call, not the author's — flagged for review.)*

### Analytics: server-side, no GTM

Google Tag Manager was in the original requirements and has been **dropped**.
Counting repeat visits requires a persistent per-visitor identifier, which is
not strictly necessary for the service and therefore requires consent under
GDPR/ePrivacy before being set — putting a consent banner over the hero, which
is an explicit anti-goal.

Visit counts will instead be aggregated server-side from CloudFront access
logs. No cookies, no banner, no third-party script in the page. The trade
accepted: no tag-management convenience, and no cross-session identity beyond a
rough returning-visitor count.

**Scope in v1.** CloudFront writes access logs to S3; nothing else is built.
No scheduled aggregation job, no rollup table, no read path in the API, and the
count is not displayed on the page — all of which would reintroduce the
persistent state that "no database" rules out. The author queries the logs with
Athena when curious. Scheduled aggregation is a v2 concern if the number turns
out to matter.

**Privacy obligation.** Correlating client IPs across days to derive "returning"
is still processing personal data, even without a cookie. v1 therefore ships a
short privacy note stating what is logged, why, and for how long, with a log
retention period set explicitly on the bucket rather than left to default.
Dropping GTM reduced the exposure; it did not eliminate the obligation.

### Solar Fire: validation oracle, not a data source

The author has Solar Fire locally. Investigated and rejected as an automation
source: it has no documented command-line interface or scripting API, only
"Astrologer's Assistant" (a GUI macro recorder) and a utilities menu for
launching external programs. Nothing drivable from a scheduled build.
Astrolabe's own documentation also states its bundled reports are not licensed
for batch or commercial use.

**Its actual use:** cast charts by hand for a set of known dates and locations,
and assert the Rust output matches to within an arcminute. This is a genuinely
strong test suite and worth surfacing in the README.

## Deferred to v2

- **Star map.** A graphic of the stars overhead. Research found this
  tractable: `d3-celestial` ships Hipparcos star data as GeoJSON, accepts an
  observer lat/lon via `Celestial.location([lat, lon])`, and takes custom
  objects as `[ra, dec]` in degrees — so the Rust service need only supply
  planetary right ascension and declination. Deferred because it is the only
  element on the page that is atmosphere rather than information, and the most
  likely to absorb disproportionate time.
- **Rarity context on aspects.** Annotating a prominent aspect with when the
  same pair last perfected the same angle ("first since June"). Requires
  searching backwards over months of ephemeris per aspect shown, which is the
  single heaviest thing that would sit on the request path — and therefore the
  main threat to the server-rendered first paint. Deferred so v1's response
  stays a pure forward computation. If it returns, it should be precomputed on
  a schedule rather than derived per request.
- **Accounts, birth chart storage, personalised readings.** The intended
  direction of the project. v1's architecture should not obstruct it; v1
  should not begin it.

## Settled after review

A builder's review of the first draft raised these. They were decided rather
than returned to the author, and are recorded here so those calls are visible.

- **Mobile is a first-class target for v1.** Most anonymous traffic to a
  public page is mobile, and the two signature elements are the ones that
  suffer most from a retrofit: a horizon axis with content above and below it,
  and a multi-column register with weighted and secondary bands. Both are
  designed for small screens from the start. The brainstorming mockups were
  desktop-only and are not the reference for this.
- **WCAG AA contrast is a hard requirement.** This constrains the palette
  function itself: text colours are derived within a luminance envelope rather
  than being free to be true to the sky at every solar altitude. Where the two
  conflict, contrast wins and the sky colour is adjusted. Reduced motion is
  respected; keyboard focus is visible.
- **"Not your location?" is explanatory text in v1, not a control.** Letting a
  visitor set their own location needs either a place-name dataset in the
  Lambda or a geocoding service — and the latter reintroduces precisely the
  third-party API dependency that the central decision of this design removed.
  Location override is a v2 concern, and belongs with accounts.
- **AWS defaults.** `us-east-1`, which CloudFront requires for ACM
  certificates anyway. No custom domain in v1; the CloudFront distribution
  domain is sufficient for a portfolio link. Both are trivially overridable if
  the author's existing projects set a convention worth matching.

## Left to the builder

Decisions a competent builder should make without returning to the author:

- **Aspect set.** Which aspects count as major — conjunction, opposition,
  trine, square and sextile at minimum. Orbs are decided above.
- **Applying versus separating.** The register displays this already. Whether
  a separating aspect is given a narrower orb than an applying one, as some
  traditions hold, is the builder's call.
- **CloudFront cache key strategy.** Caching on raw latitude and longitude
  will shatter the cache, as every visitor has slightly different coordinates.
  Rounding to approximately 0.1° before it reaches the cache key is suggested;
  the accuracy cost is on the order of thirty seconds of sunrise time. See
  "Caching and cost" for why this is a latency decision rather than a cost one,
  and for how little the document cache is expected to buy at low traffic.
- **Geolocation fallback** for requests lacking the extended CloudFront
  headers. Degrade to `CloudFront-Viewer-Country` plus a country-centroid
  coordinate shipped in the binary. See "Settled after review" for the limits
  on the accompanying affordance.
- **Night palette.** The time-of-day gradient was only mocked at afternoon.
  The full day cycle — civil, nautical and astronomical twilight through to
  night — needs working out against real solar altitude values.
- **React build tooling and state management.** Unconstrained.
- **Timezone handling.** The IANA zone arrives from CloudFront; whether to
  resolve it server-side or pass it to the client is open.
