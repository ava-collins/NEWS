# Sky page (NEWS)

A server-rendered page showing the sky for the visitor's place and time. See
`README.md` for the layout, conventions, commands and deploy steps.

## Linear

Work is tracked in the `NEWS` project, team `AVA`. Follow the
`agentic-engineering` plugin's `linear-habits` skill for Linear writes and
`groom-issue` before an issue is built.

| Skill's name | Status here |
|---|---|
| Backlog | Backlog |
| Ready | Todo |
| In Progress | In Progress, then In Review while a PR is open |
| Done | Done |

Linear moves a linked issue to Done when its PR merges. Post the evidence
comment before the merge. If a check can only run after deploy, reopen the
issue until it passes.

## Checks

In a new checkout, run `npm ci` first.

Run what CI runs:

- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test`
- `cargo test --release -p skyfield --test aspects aspects_for_a_day_stays_inside_the_first_paint_budget -- --exact --nocapture`
- `npm run lint --workspaces`
- `npm test --workspaces`

Merging does not deploy. Deploying is a separate, manual step.

## Decisions

The spec, plan and decision record are in the Obsidian vault, at the path in
`README.md`. Read `decisions.md` before changing the ephemeris, caching,
privacy or palette code.
