# Decisions taken during execution

Sixty-seven rulings made while building v1, in the order they were made. Each
is a decision the plan was wrong about, ambiguous about, or silent on, settled
without stopping to ask. They are recorded here because a decision taken on
someone's behalf that nobody can find afterwards was a decision taken in
secret.

**How to use this.** Scan the headings. Anything that looks wrong to you is
worth reworking — these were judgement calls under time pressure, not
certainties. The "cost if wrong" line says what you are risking by leaving
each one alone.

Eleven of these correct errors in the plan that implementers found while
building. Those are marked **[plan error]**. Five of the eleven were tests
that could not fail.

---

## Pre-flight (before any code)

A scan of the plan against itself, before Task 1, found eleven conflicts
between tasks.

- **R1** `lint` scripts required in both npm workspaces. *Cost: red CI, caught immediately.*
- **R2** The `Ephemeris` trait widened to cover every engine query, because Task 3's signatures bypassed it. The spec names that boundary a required mitigation for swapping the AGPL engine; a boundary two of three call sites skip is not a boundary. *Cost: a slightly wider trait.*
- **R3** `sky_at` calls `solar_day` twice — this date and the next — because `next_sunrise` had no producer. *Cost: nocturnal hours wrong after sunset, which Task 4's test could not catch.*
- **R4–R6** Derives and the `chrono-tz` serde feature. *Cost: compile errors.*
- **R7** `GeoSource` carries `#[serde(rename_all = "camelCase")]`. Without it the frontend's estimated-location line silently never renders. *Cost: a feature that fails with no error anywhere.*
- **R8** Vite manifest read at startup, not `include_str!`, so the Rust crate builds without the frontend. *Cost: a deadlocked build order.*
- **R9** Log retention fixed at 30 days in both the bucket and the privacy note. *Cost: a privacy note contradicting the bucket — the exact failure the spec's privacy section exists to prevent.*
- **R10–R12** `pair_orb_for` kept deliberately; `GeoSource` derives; `geoSource` a required prop.

## The ephemeris (Task 2)

- **R13** The `minimatch` advisory via `typescript-eslint` accepted — dev-only, reaches no shipped artifact.
- **R14** `--all-targets` added to clippy, so test code is linted.
- **R15** No git remote exists, so CI has never run. **Still true. The first push is the real test.**
- **R16** `--no-error-on-unmatched-pattern` removed once TypeScript files existed.
- **R17** Moieties made a loadable table rather than `include_str!` alone, because the spec requires tuning "without a rebuild". *Cost: one extra parameter on three functions.*
- **R18** **[plan error]** The plan asserted Mercury retrograde on 2026-02-20. Horizons shows it direct then, stationing ~02-26. The test asserted the opposite of the truth. Corrected to 2026-03-05.
- **R19** `toml` and `serde_json` accepted as dependencies.
- **R20** **[plan error]** My `REF_PLANE='ECLIPTIC'` instruction does not apply to Horizons OBSERVER tables. The implementer's `QUANTITIES='31'` is correct.
- **R21** The Solar Fire convention spot-check cannot be delegated. **Still outstanding — see the handover note.**
- **R22** `MoietiesError` kept distinct from `EphemerisError`: reporting a mistyped config key as an engine failure would misstate the fault's origin.
- **R23** Transitive licence audit of the `siderust` dependency tree never done. *Cost: an AGPL-incompatible transitive dependency discovered late. Worth one pass before any release.*
- **R24** `PlutoAltitude` kept — the trait's `altitude` is total over `Body`, so without it the method must panic on one of ten inputs.
- **R25** Altitude values had no oracle; a Horizons altitude fixture added in Task 3.
- **R26** Per-call cost deferred to Task 5 with a required release-mode measurement.
- **R27** The supported range ends 2033-09-01 — a compiled ΔT snapshot in `siderust`, not astronomy. Past it the backend **panics**. A test ties the constant to the backend's own horizon, and a staleness alarm fails twelve months out. *Cost if the alarm is removed: the site breaks in 2033 with no warning.*

## Sunrise, moon phase, rulers (Tasks 3–4)

- **R28** **[plan error]** The plan's NYC sunrise and sunset were **mockup placeholders I invented for a design and then wrote in as assertions.** Horizons: 06:39:25 and 16:40:32, not 06:42 and 16:38. Tolerance tightened from 2 minutes to 30 seconds.
- **R29** **[plan error]** The plan said truncate arcminutes while asserting the rounded value. Round to arcsecond, then truncate.
- **R30** `siderust`'s Moon altitude is off by up to 1.27°, undiagnosed. Nothing in v1 uses it. **This blocks the v2 star map** and must be diagnosed before that work.
- **R31** Two missing branch tests ruled in scope, not deferrable.
- **R32** **[plan error]** My DST test could not be reached by a DST transition — `planetary_hours` takes UTC instants. Real DST coverage moved to Task 6.
- **R33** A normal day with no next sunrise returns its twelve daylight hours rather than nothing.
- **R34** **[plan error]** Nothing tested the defining property of planetary hours — that day and night hours differ in length. An implementation splitting 24 hours evenly passed every test in the task.

## Aspects (Task 5)

- **R35** `window_hours` is the total span: 24 means ±12 hours. *Cost: an aspect perfecting 18 hours out drops from the time filter, though the orb filter still admits it when tight.*
- **R36** Performance resolved at 82 ms release-mode, inside a 100 ms budget — by cutting an apparent-position evaluation from three to one, which beat the memo cache I proposed.
- **R37** **[plan error]** The retrograde test **could not fail**, proven by swapping in naive bisection. `AspectEvent` carries a single `exact`, so uniqueness was guaranteed by the type, not the algorithm. Replaced with a synthetic turning-point fixture.
- **R38** Engine-layer optimisations accepted; `[profile.dev.package.siderust] opt-level = 3` cut the debug suite from 40 s to 4.7 s.
- **R39** **[plan error]** My replacement test sampled the fixture's vertex, where the sign is floating-point noise. Moved to +3 h.

## The aggregate and the web layer (Tasks 6–9)

- **R40** A **nightly seven-hour hole**: `current_hour` was `None` from local midnight to sunrise, because the hour window was built from the calendar date rather than the one containing the instant. *Cost of the fix: before dawn the hour sequence is seeded by the previous day's ruler, which no viewer can see.*
- **R41** One polar test cannot fail and is kept as documentation, labelled in the source.
- **R42** The domain exports its own supported range, three days inside the engine's, because composing a sky touches neighbouring dates. **Task 9 branches on `sky_is_supported`, not the engine's predicate** — otherwise a 500 on a request the predicate approved.
- **R43** **[plan error]** My one-day margin was wrong; widened to three. Probing across UTC+14 and UTC−11 showed 36 h inside the bound still fails.
- **R44** **[plan error]** The antimeridian test was arithmetically impossible — 179.97 and 179.93 straddle the rounding boundary. The real invariant is that +180 and −180 are one cell.
- **R45** Centroids spot-checked: ten match the CIA World Factbook exactly. *Cost: a coordinate error for a rare country, on a location the page already labels estimated.*
- **R46** A missing timezone header estimates from longitude rather than defaulting to UTC. A visitor at 139°E would otherwise see the **wrong date** for nine hours a day.
- **R47** The contrast loop was unbounded — it terminated only because the push direction happened to be right. On the request path that is a request that never returns.
- **R48** **[plan error]** My stated reason for Oklab was false: injecting sRGB passes the continuity test. The choice is right; the justification was not.
- **R49** The sunrise text flip is unavoidable and is pinned rather than smoothed.
- **R50–R53** Palette chain: anchors reviewed, the fallback tested rather than merely unreached, polarity chosen by which extreme passes, and **R51 [plan error]** — the contrast verification values I specified were **all greys**, so swapping the red and blue channel weights passed every one of them, and every accessibility sweep too.
- **R54** The −0.833° horizon shared as one constant between the palette and the ephemeris.
- **R55** The register lost its weighted banding and **a test passed on the wrong content** — it asserted a caption while the table beneath held the wrong data. Found by rendering the page.
- **R56** "First quarter, 34% illuminated" — the name and figure contradicted each other. Principal phases narrowed from 45° bands to ±5°. Found by reading the rendered page.

## Frontend and infrastructure (Tasks 10–12)

- **R57** **[plan error]** My plan had React rebuilding the whole page over an askama template — one layout in two languages. The spec said "hydrates on top for anything interactive", the island pattern. **This makes the no-JavaScript guarantee structural: no code path has React owning content.**
- **R58** The clock reads the browser's time, not the server's instant plus elapsed. On a CDN-cached page the latter stays permanently behind.
- **R59** A local `/assets/*` route, so the only client behaviour in the project can be observed before deploying.
- **R60** A deferred minor promoted after rendering at 375px: a quarter of every aspect row was an unlabelled value.
- **R61** **[plan error]** My "exactly one OAC" assertion forced `AuthType: NONE`, leaving the Lambda **publicly reachable** — bypassing the geo headers, the cache and the access logs. Now `AWS_IAM` with a second OAC.
- **R62** **[plan error]** The document cache **provably never hit**: CloudFront keys from raw headers before the Lambda runs, so the Rust rounding did nothing for caching. The plan's "0.1° cache cell" language described something that did not happen.
- **R63** The handler refuses caching when the edge key is untrustworthy. Without it, a key that collapsed would serve **one visitor's sky to everyone in their country**. The failure mode is now "not cached" rather than "wrong".
- **R64** The privacy note described cross-day IP comparison that does not happen.
- **R65** The overclaim guard was a substring denylist and could only catch the sentence it was built from. Replaced with a structural assertion that no processing resources exist.
- **R66** The note's claim that location "appears only in the access log" was false — CloudFront's log format has **no location fields at all**. The corrected note is more favourable to visitors.
- **R67** A cookie test passed on the opposite claim: `contains("third parties")` is satisfied by "data is shared with third parties".

---

## Still outstanding

- **R21 — the Solar Fire convention check.** Needs the author's own install. Horizons validates the astronomy; only Solar Fire confirms the conventions match what you actually use. Worksheet at `crates/skyfield/tests/fixtures/solar-fire-check.md`.
- **R15 — CI has never run.** No remote exists. The first push is the real test.
- **R23 — transitive licence audit** of the `siderust` dependency tree, before any release.
- **R30 — the Moon altitude defect**, before the v2 star map.

### Smaller, from the final review

- The 200 ms latency budget only runs in a release build; CI enforces the 5 s debug bound, which would not catch a 2× slowdown. One scoped `--release` step closes it.
- `web/src/__fixtures__/page.html` is stale against the current markup. No test reads the stale parts; regenerating it needs four Clock expectations rewritten.
- By day the quiet tier is purely typographic — `muted` equals `text` at 195 of 361 altitudes. The 11.5px uppercase column headers deserve a look on a real phone.
- `og:url` and the canonical link stay absent until `SKY_BASE_URL` is set at deploy time. Intentional, but it means link previews are incomplete until then.
- The register's prominent band carries eight-plus slow aspects at once, all in orb for months, so the day's actual news is hard to pick out. The orbs are configuration and tunable without a rebuild; sorting aspects that perfect today to the top would also work.
