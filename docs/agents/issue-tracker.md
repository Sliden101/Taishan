# Issue tracker: Local Markdown

Issues and specs for this repo live as markdown files in `.scratch/`.

## Conventions

- One feature per directory: `.scratch/<feature-slug>/`
- The spec is `.scratch/<feature-slug>/spec.md`
- Implementation issues are one file per ticket at `.scratch/<feature-slug>/issues/<NN>-<slug>.md`, numbered from `01`, never a single combined tickets file
- Triage state is recorded as a `Status:` line near the top of each issue file (see `triage-labels.md` for the role strings)
- Comments and conversation history append to the bottom of the file under a `## Comments` heading

## Archive

Completed features move to `.scratch/archive/<feature-slug>/`. Archived directories are history;
they are not active work and must not be scanned for the frontier.

Add the archive state near the top of the archived spec:

```markdown
**Status:** done
**Archived:** YYYY-MM-DD
**Shipped in:** `<commit>`
```

If the feature shipped only partly, use `**Status:** partial`, `**Shipped through:** <commit>`, and
a `**Remainder moved to:**` line naming the active follow-up spec. A follow-up gets a new thin spec
and tickets that point back to the archived spec and tickets; do not move or rewrite the historical
ticket files.

Do not backfill historical acceptance checkboxes when archiving. The archive is a snapshot, and
`scripts/check-ticket.sh` enforcement applies to active tickets only.

## Ticket status

Implementation tickets start with a triage status such as `ready-for-agent` and end in one of two
states:

- `partial` — work stopped while at least one acceptance criterion is still unchecked. Append a
  `## Handoff` section that lists the remaining criteria and the reason they are blocked.
- `done` — every acceptance criterion is checked and `scripts/check-ticket.sh <ticket>` passes.

Never mark a ticket `done` with unchecked acceptance criteria. Finish the work or mark it `partial`;
the check script fails a `done` ticket with unchecked criteria. A `partial` ticket with every
criterion checked is also rejected, so promotion to `done` is explicit.

`done` is terminal. A follow-up needs a new ticket. Wayfinding tickets use their own
`claimed`/`resolved` statuses and are outside this implementation lifecycle.

## Closing a ticket

1. Check every acceptance criterion that is complete. Leave unmet criteria unchecked.
2. Run `scripts/check-ticket.sh <ticket>` from the repo root.
3. If it passes, set `**Status:** done` and commit. If it fails, set `**Status:** partial` and write
   the `## Handoff` section.

## When a skill says "publish to the issue tracker"

Create a new file under `.scratch/<feature-slug>/` (creating the directory if needed).

## When a skill says "fetch the relevant ticket"

Read the file at the referenced path. The user will normally pass the path or the issue number directly.

## Wayfinding operations

Used by `/wayfinder`. The **map** is a file with one **child** file per ticket.

- **Map**: `.scratch/<effort>/map.md` (the Notes / Decisions-so-far / Fog body).
- **Child ticket**: `.scratch/<effort>/issues/NN-<slug>.md`, numbered from `01`, with the question in the body. A `Type:` line records the ticket type (`research`/`prototype`/`grilling`/`task`); a `Status:` line records `claimed`/`resolved`.
- **Blocking**: a `Blocked by: NN, NN` line near the top. A ticket is unblocked when every file it lists is `resolved`.
- **Frontier**: scan `.scratch/<effort>/issues/` for files that are open, unblocked, and unclaimed; first by number wins.
- **Claim**: set `Status: claimed` and save before any work.
- **Resolve**: append the answer under an `## Answer` heading, set `Status: resolved`, then append a context pointer (gist + link) to the map's Decisions-so-far in `map.md`.
