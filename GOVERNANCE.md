# Governance

This document explains how decisions are made in **Bookself** and how people
gain responsibility. It exists so nobody has to guess, and so disagreements have
a process instead of a fight.

## Current model: BDFL with maintainer input

Until the project has three or more active maintainers, the project lead
(@GarvitRakhechaa) has final say on disputed decisions. Everything else is decided by
**lazy consensus** (see below). The lead commits to publishing the reasoning
behind any decision they make unilaterally.

## Roles

| Role | What they can do | How you get it |
|---|---|---|
| **User** | Use the software, open issues, join Discussions | Show up |
| **Contributor** | Submit PRs, review others' PRs | Have a PR merged |
| **Triager** | Label, close, and reproduce issues | Nominated by a maintainer after sustained, helpful triage |
| **Maintainer** | Merge to `main`, cut releases, manage repo settings, vote on governance | Nominated by an existing maintainer, approved by all current maintainers, after consistently contributing for ~3 months |
| **Lead** | Tie-breaker, final call, security contact | Steps down voluntarily or by maintainer vote |

Maintainers are listed in [`MAINTAINERS.md`](MAINTAINERS.md). All maintainers
have 2FA enabled and publish/release access is held by at least two people.

## Decision making

### 1. Lazy consensus (default)
Proposal is opened (issue, PR, or Discussion). If no maintainer objects within
**5 working days**, it is accepted. Silence is consent — but only for reversible
or small changes.

### 2. Vote (when lazy consensus fails)
Maintainers vote: 👍 approve, 👎 block (must include a reason and a path forward),
🤷 abstain. A simple majority of maintainers decides; a single block triggers
discussion, not a veto, unless it concerns security or the project's non-goals.

### 3. RFC process (large changes)
Any of these require an RFC in `docs/rfcs/` before code:

- Public API additions or breaking changes
- New runtime dependencies
- Changes to governance, licensing, or the release process
- Anything that meaningfully changes the project's scope

RFC format: **Problem → Constraints → Options considered → Proposal →
Migration/compatibility → Open questions**. Decision is recorded in the PR that
merges the RFC, and the RFC file stays in the repo as history (status:
`accepted` / `rejected` / `superseded by RFC-000N`).

### 4. Security decisions
Handled privately by maintainers; disclosed after a fix ships. See
[SECURITY.md](SECURITY.md).

## Disagreement and removal

- Technical disagreement: state the trade-off in writing, appeal to the
  project's stated goals, and accept the outcome once decided.
- Code of Conduct violations: handled per [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
- Maintainer inactivity: after **6 months** without activity, a maintainer moves
  to *emeritus* status (honoured, no permissions). They may return by asking.
- Removing a maintainer for cause requires a unanimous vote of the other
  maintainers and a written explanation shared privately.

## Non-goals

Recorded in [ROADMAP.md](ROADMAP.md). They keep the project small and are not
open to renegotiation every quarter.

## Changes to this document

Changes to governance require an RFC and approval from all current maintainers.
