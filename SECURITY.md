# Security Policy

## Supported versions

Bookself is in **beta** (0.2.x). Security fixes land on the latest release only.

| Version | Supported |
|---|---|
| 0.2.x (latest) | Yes |
| < 0.2 | No - please upgrade |

## Reporting a vulnerability

**Please do not report security issues in public GitHub issues, Discussions, or social media.**

Report privately using one of:

1. **GitHub Security Advisories** (preferred):
   https://github.com/garvitrakhechaa/bookself/security/advisories/new
2. Email: `garvitrakhecha786@gmail.com` - put `SECURITY` in the subject line

### What to include

- Affected version(s) and platform
- A description of the issue and its impact
- Steps to reproduce, or a proof of concept (a failing test is ideal)
- Any suggested fix or mitigation
- Whether you plan to publish a write-up, and when

### What to expect

| Stage | Target |
|---|---|
| Acknowledgement of report | within 3 business days |
| Initial assessment and severity | within 7 days |
| Fix or mitigation plan | within 30 days (critical: 7 days) |
| Public disclosure | coordinated with reporter |

We will:

- Keep you updated through the private advisory thread
- Credit you in the advisory and release notes (unless you prefer to stay anonymous)
- Not take legal action against good-faith research that follows this policy

## Scope

In scope: this repository's source code, the published release binaries, and the
build/CI workflow.

Out of scope:

- Vulnerabilities in third-party dependencies - report those upstream. We track
  them with Dependabot, `cargo audit` and `cargo deny`.
- Social engineering of maintainers.
- Anything that requires an already-compromised machine: Bookself is a fully
  offline desktop app and never opens a network port.

## Threat model in one line

Bookself stores your books in one local SQLite file and makes **zero** network
calls, so the realistic attack surface is (a) a malicious `.db` file handed to
you by someone else, and (b) a compromised dependency at build time. We defend
against both: `PRAGMA integrity_check` plus a 7-point doctor on every open, and
pinned, audited dependencies in CI.

## Safe harbour

We consider security research conducted under this policy to be authorised. We
will not pursue or support legal action against researchers who avoid privacy
violations, avoid data destruction or service degradation, and give us
reasonable time to fix before disclosure.

## Our commitments

- 2FA enforced for all maintainers
- Dependencies monitored via Dependabot, `cargo audit` and `cargo deny` in CI
  (`.github/workflows/security.yml`)
- Secret scanning with gitleaks on every push
- Dependency review on every pull request (blocks high-severity additions)
- OpenSSF Scorecard published weekly
- Releases built in CI from tagged commits - never from a laptop

## Hardening notes for users

- Keep `%APPDATA%\Bookself\books.db` on a disk you control; treat it like a
  cheque book. See `docs/offline-first.md`.
- Keep automatic backups on (last 10 kept). The app makes a safety copy before
  every restore.
- Run the built-in **integrity doctor** after copying books between machines.
