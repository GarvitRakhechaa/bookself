# ADR-001: Apache-2.0 licence

- **Status:** accepted
- **Date:** 2026-12-26

## Context

Bookself is an accounting application for Indian businesses. It will be used by
businesses and possibly by companies that want to embed or host it. It is also a
new project whose biggest risk is *nobody using it*, not *someone copying it*.

Options considered:

| Licence | Effect |
|---|---|
| MIT | Simplest, most permissive, no patent clause |
| **Apache-2.0** | Permissive + explicit patent grant + trademark clause + NOTICE requirements |
| MPL-2.0 | File-level copyleft; changes to files must be published |
| AGPL-3.0 | Network use forces source disclosure — protects against a closed SaaS fork |
| BSL / SSPL | Not OSI-approved; community trust cost |

## Decision

**Apache-2.0.**

## Reasons

1. **Patent grant.** Accounting software touches GST/`decimal`/reporting logic; a patent
   grant removes a class of risk for corporate adopters. MIT gives none.
2. **Adoption first.** Early-stage projects need users and contributors more than they
   need protection from hypothetical competitors. AGPL would push away the very
   companies most likely to file good bug reports.
3. **Still commercially usable.** Finance teams can use Bookself internally and in
   products without legal review, which is what gets it adopted.

## Consequences

- Anyone may fork Bookself and even sell a hosted version without contributing back.
  Accepted risk at this stage.
- Contributors keep their copyright; the DCO (`git commit -s`) replaces a CLA, so no
  paperwork and no relicensing rights transfer.
- **If the project later needs network copyleft**, changing the licence requires every
  contributor's permission (or a full rewrite of their contributions). This is a
  one-way door in practice — which is exactly why it is written down here now rather
  than decided in a panic later.

## Revisit if

- A closed-source SaaS fork is actively harming the project, or
- A foundation or a company wants to acquire/standardise the project with a different
  licence.
