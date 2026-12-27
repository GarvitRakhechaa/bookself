# Cutting a release

A release here is a **tag**, and the tag does the publishing. Pushing `v0.9.0` starts
`.github/workflows/release.yml`, which builds three platforms, compiles the Windows
installer, writes the release page from this repository's own `CHANGELOG.md` and attaches
the binaries. The release is published by `github-actions[bot]`.

That means there is nothing to remember about permissions: **no token, no `gh release
create`, no drafting a release in the browser.** One `git push` of a tag is the whole act.
What this file is for is the part that *does* take a memory: making the three version
numbers agree before the tag goes up, and knowing what to do when the workflow goes red.

## 1. The gate: three places, one number

| Place | Must say | Checked by |
|---|---|---|
| `Cargo.toml` → `[workspace.package] version` | `x.y.z` | the `verify` job |
| `CHANGELOG.md` → `## [x.y.z]` heading | `x.y.z` | the `verify` job |
| the tag itself | `vx.y.z` | the `verify` job |
| the tag's commit | on `origin/main` | the `verify` job |

If any of the four disagrees, `verify` stops the run inside a minute and **nothing is
published**. That is the design: a release that cannot be traced to a commit on `main`, to
a version in the manifest and to a written changelog entry is not a release.

The version numbering is the usual one: a **minor** bump for features (`0.8.0 → 0.9.0`), a
**patch** bump for fixes only (`0.6.0 → 0.6.1`). A schema change does not change the rule —
the migration is what makes an old books file open, not the version number.

## 2. What a release gate patch contains

The "release gate" is an ordinary patch, like every other one in this project: it changes
no behaviour, only the number and the words around it.

1. **`Cargo.toml`** — `[workspace.package] version = "x.y.z"`. Both crates inherit it, so
   this is one line. `Cargo.lock` will be rewritten by the next `cargo` command; commit it
   with the gate (it is never part of the handed-over patch).
2. **`CHANGELOG.md`** —
   - the finished work moves out of `## [Unreleased]` into `## [x.y.z] - YYYY-MM-DD`;
   - `## [Unreleased]` stays, holding `Nothing yet.`;
   - the section opens with a plain paragraph naming what shipped and ends with the test
     count, because that paragraph is the first thing a reader of the release page sees;
   - the compare links at the bottom of the file move on: `[Unreleased]` compares from the
     new tag, and `[x.y.z]` gets its own link.
3. **Every doc that states a count or a tag** — `docs/getting-started.md` (the two test
   counts), `docs/progress.md` (the header line: date, **tag**, tests), and
   `docs/tally-parity.md` where it names the current state.

Then the usual blocks: `cargo fmt --all -- --check`, `cargo clippy --workspace
--all-targets --all-features -- -D warnings`, `cargo test --workspace --all-features`. The
count in the changelog must be the count the tests print, and the `Compiling` line must name
the new version — that is the gate's own proof that the bump took.

## 3. Tag and push

```powershell
cd C:\Dev\bookself
git add -A
git commit -m "chore(release): vx.y.z"
git push origin main

git tag -a vx.y.z -m "x.y.z: <one line about the release>"
git push origin vx.y.z
```

The tag must be pushed **after** `main`: the workflow's `verify` job refuses a tag that is
not reachable from `origin/main`, so a tag pushed in the same breath as an unpushed `main`
is red for a reason that has nothing to do with the code.

Then watch it: **Actions → Release → the run named after the tag.** Three jobs, ten to
fifteen minutes:

| Job | What it does | Green means |
|---|---|---|
| `verify` | the four rules in §1 | the tag is publishable |
| `build` | Linux, macOS and Windows; the Windows job also installs Inno Setup and runs `scripts/build-installer.ps1 -SkipBuild` | three binaries + `Bookself-x.y.z-setup.exe` |
| `github-release` | extracts the changelog section, attests provenance, publishes | the release page exists, with assets |

## 4. The release body is the changelog section

`github-release` runs an `awk` one-liner over `CHANGELOG.md` at the tag's commit and uses
that text as the body, verbatim. Two consequences worth remembering:

- **The changelog comes first, the tag second.** Tag a commit whose `[x.y.z]` section is
  thin or missing some of the work, and the release page says exactly that.
- **Never write the notes twice.** If the body needs to be better, improve the changelog and
  move the tag (see below) — or, once the release is published, edit the body there and copy
  the change back into the repository.

A section that reads well on the release page: one paragraph of what this version is, the
bullets that a shopkeeper or an accountant would recognise, an **Upgrading** note when
there is a schema change, and the test count.

## 5. When the run goes red

Read the failing job before touching anything. The three jobs fail in three predictable
ways:

| Job | Usual cause | What to do |
|---|---|---|
| `verify` | tag not on `origin/main` (branched release, or `main` not pushed first) | push `main`, delete the tag, tag again |
| `verify` | `Cargo.toml` version ≠ tag | fix the gate, **delete the tag**, re-tag |
| `verify` | no `## [x.y.z]` section in `CHANGELOG.md` | write the section, delete the tag, re-tag |
| `build` | `--locked` with a stale `Cargo.lock` | commit the lock file, delete the tag, re-tag |
| `build` | one platform only (a `cfg` that nobody compiled) | fix the code, bump to the next patch version — a release that never published may also be re-tagged |
| `build` | `choco install innosetup` hiccup, a runner time-out | **Re-run all jobs**; do not touch the tag |
| `github-release` | permissions block changed, artifact upload incomplete | **Re-run all jobs** |

The order matters: **re-run first, re-tag second.** Most red runs are a flake on one runner.

Deleting and re-making a tag that never produced a release:

```powershell
git tag -d vx.y.z
git push origin :refs/tags/vx.y.z
# fix the gate, commit, push main
git tag -a vx.y.z -m "x.y.z: <one line>"
git push origin vx.y.z
```

**Moving a tag in place** is allowed in exactly one situation — the tag is minutes old and
**no release exists for it yet**:

```powershell
git tag -f -a vx.y.z -m "x.y.z: <one line>"
git push --force origin vx.y.z
```

Once a release page exists, a tag is history: never force-push it. Cut the next version
instead.

## 6. A version whose workflow failed, later

The tag stays where it is; the release was simply never published. Open **Actions →
Release**, find the run for that tag, and **Re-run all jobs**. If the failure needs a code
fix, do not rewrite the old tag — fix it forward, and let the next version be the one that
is published. A version number that never reached the world is a note in the changelog, not
a hole to be filled by force.

## 7. Never

- never `gh release create`, and no PowerShell script holding a personal access token —
  the workflow already has the permission it needs, and a token on a counter machine is a
  risk with no upside;
- never create the release by hand in the browser;
- never tag a commit whose `CHANGELOG.md` has no section for that version, or whose tests
  are red;
- never force-push a tag that has a published release;
- never bump the version without folding the changelog: the release body comes from that
  fold.

## 8. The checklist

```text
[ ] Cargo.toml: [workspace.package] version = x.y.z
[ ] CHANGELOG: [Unreleased] holds "Nothing yet."
[ ] CHANGELOG: ## [x.y.z] - YYYY-MM-DD with a summary paragraph and the test count
[ ] CHANGELOG: the compare links point at the new tag
[ ] docs/getting-started.md, docs/progress.md (date, tag, tests), docs/tally-parity.md
[ ] cargo fmt --all -- --check
[ ] cargo clippy --workspace --all-targets --all-features -- -D warnings
[ ] cargo test --workspace --all-features   (the count matches the changelog)
[ ] cargo says "bookself-core vx.y.z"       (the bump took)
[ ] git add -A; git commit -m "chore(release): vx.y.z"; git push origin main
[ ] git tag -a vx.y.z -m "..."; git push origin vx.y.z
[ ] Actions -> Release -> verify, build x3, github-release all green
[ ] the release page shows the changelog section, and Bookself-x.y.z-setup.exe is attached
```
