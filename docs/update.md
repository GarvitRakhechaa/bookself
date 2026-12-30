# Updates

Bookself keeps itself up to date without becoming a service. There is one request, it asks one
question, and it says nothing about the shop. This page is the whole story: what is asked, what
is sent, what the button does, and what the updater will not do even when it could.

## What is asked, and when

Once a day the window fetches one small file:

```
https://github.com/GarvitRakhechaa/bookself/releases/latest/download/version.txt
```

Its whole contents are three numbers and a newline -- `0.13.0`. Nothing is parsed except that,
and a file the window cannot read is treated as no answer at all: a truncated download must never
look like a new version. If the version there is newer than the one running, the top bar grows a
button that says so. If it is not, the window says nothing and goes back to being a ledger.

The 24 hours are counted from the last check that *finished*, and are kept in the books file
(`app_meta`, key `update_checked_at`) so the answer survives restarts. The first check of a new
books file happens on the first frame, because a shop that has just installed this build has no
other way of hearing about the next one.

Anything can check sooner: **Settings → Updates → Check now**. That button works even when the
automatic check is switched off, because pressing it *is* the shop asking.

## What is sent

One `GET`, for one file, over HTTPS. There is no identifier, no installation id, no company name,
no voucher count, no version of the books, no "hello". GitHub sees the same thing it sees when
anybody opens the releases page: an IP address and `curl`'s user agent.

The check can be turned off entirely -- **Settings → Updates → Check by itself**, stored as
`update_check` (`on`/`off`, default `on`). With it off, nothing leaves the machine until the shop
presses a button.

## Pressing Update

Five steps, in this order, and nothing is replaced until step three has passed:

1. **Download.** The new program for the version the check found, to
   `%APPDATA%\Bookself\updates\Bookself.exe.part` (see [Where the files go](#where-the-files-go)).
   The download runs on a thread of its own with a 10-minute ceiling, and the window shows bytes
   arriving (`Downloading 42% (5.1 / 12.0 MB)`) -- the percentage appears only when the other end
   said how big the file is. The counter keeps working the whole time.
2. **Check.** The release publishes `SHA256SUMS` beside the program. The window reads the line for
   `Bookself.exe`, hashes what it downloaded, and compares. A file that fails its own check is
   **deleted**, not kept.
3. **Move aside.** The running `Bookself.exe` is renamed to `Bookself.old.exe`. Windows will not
   let a running program be overwritten, but it will let it be renamed -- this is why the update
   needs no administrator and no installer.
4. **Put in place.** The checked file is copied to the name the shop starts. If the copy fails,
   the old file is put back and the window says so: a shop must not be left without a program
   because an update half happened.
5. **Start.** The new copy is started and the old window closes itself. The next start deletes
   `Bookself.old.exe`. The new copy says **Updated to 0.13.0** once, in Settings, and then forgets
   it.

The books file is never touched by any of this, and no voucher is written after step five: the
window closes through its normal exit, not through an abort.

## Where the files go

| What | Where |
|---|---|
| The download, before and after its check | `%APPDATA%\Bookself\updates\Bookself.exe` (plus `Bookself.exe.part` while it is arriving) |
| The program that was replaced | `<the folder Bookself runs from>\Bookself.old.exe`, deleted on the next start |
| The shop's answer about checking | the books file, `app_meta` keys `update_check` and `update_checked_at` |
| The version just installed, once | the books file, `app_meta` key `update_just_updated` |

Nothing is written into `Program Files`, nothing needs the machine's administrator, and the
download folder can be deleted at any time.

## What it will not do

- **It never installs anything without a press.** A newer version is a button, not an event.
- **It never replaces a build that was not installed.** A `cargo run` binary lives under
  `target\`; replacing that file would break the next build and change nothing the shop starts, so
  the updater downloads and checks and then says where the file is instead.
- **It never touches the books.** No schema step, no migration, no backup is skipped because of an
  update. A books file from a newer version is still refused by an older program, as always.
- **It never asks for a password.** No elevation, no service, no scheduled task.

## The honest limits

- **The program is not code-signed.** Windows SmartScreen may warn the first time. That is a
  decision about cost (a certificate is a yearly fee), not a claim that the file is unsafe -- but
  it is the shop's decision to make, so it is written down here.
- **A checksum is not a signature.** `SHA256SUMS` comes from the same release as the program it
  describes. It proves the file arrived whole and unchanged on the way; it does **not** prove the
  release itself is ours. An attacker who could publish a release could publish a matching checksum
  too. The defence that matters today is that nobody but the maintainer can publish a release.
- **The secure half is borrowed, and that is deliberate.** TLS is `curl`'s, using the certificate
  store Windows keeps up to date. Bookself ships no root certificates of its own and no HTTP
  client crate; if `curl` is missing (it is present on Windows 10 1803 and later, and on macOS and
  Linux), the check simply fails quietly.
- **A shop already on 0.12.0 has to install 0.13.0 by hand, once.** The updater is *in* 0.13.0;
  the copy that is already installed has no updater to run. From 0.13.0 onwards, updates are a
  button.
- **GitHub is a single point of failure.** A network that blocks `github.com` sees "could not
  reach GitHub" and nothing else: no retry storm, no error dialog, no nagging.

## When it fails

| What happened | What the shop sees | What is left on disk |
|---|---|---|
| No internet, or `github.com` blocked | *Could not reach GitHub. Your books are not affected.* | nothing |
| The download stopped halfway | *The download did not finish. Nothing was replaced; try again.* | the `.part` file, deleted on the next attempt |
| The file does not match its checksum | *The file that arrived is not the file that was published. Nothing was replaced.* | nothing -- the bad file is deleted |
| Windows or the file system refused the swap | *This computer would not let Bookself replace its own file. Use the page to install it.* | the old program, still working |
| A test build was asked to update | *Downloaded and checked. This is a test build, so nothing was replaced.* + the path | the checked file, in the updates folder |

The raw words of the machine are kept in brackets after the sentence (an `os error 5`, say),
because an update that fails twice with the same detail is a bug worth reporting.

## Trying it before there is a release

The updater can be pointed somewhere else with one environment variable, so the whole download →
check → swap → restart path can be walked today, with no release and no internet:

```powershell
# A fake release, in the shape GitHub uses.
New-Item -ItemType Directory -Force C:\Dev\fake\latest\download, C:\Dev\fake\download\v0.13.0 | Out-Null
"0.13.0" | Out-File -Encoding ascii C:\Dev\fake\latest\download\version.txt
Copy-Item target\debug\bookself.exe C:\Dev\fake\download\v0.13.0\Bookself.exe
$sum = (Get-FileHash C:\Dev\fake\download\v0.13.0\Bookself.exe -Algorithm SHA256).Hash.ToLower()
"$sum  Bookself.exe" | Out-File -Encoding ascii C:\Dev\fake\download\v0.13.0\SHA256SUMS

# A copy of the program outside target\, or the swap is refused on purpose.
New-Item -ItemType Directory -Force C:\Dev\play | Out-Null
Copy-Item target\debug\bookself.exe C:\Dev\play\Bookself.exe

$env:BOOKSELF_UPDATE_BASE = "file:///C:/Dev/fake"
$env:BOOKSELF_DB = "C:\Dev\scratch2.db"
C:\Dev\play\Bookself.exe
```

Change one digit of `SHA256SUMS` and press Update again: the window must refuse the file and leave
the program alone. That is the test that matters.

This is a test hook, not a way around the check: the checksum is read from the same base the
program came from, so a folder can only install a file that its own `SHA256SUMS` vouches for.

## For maintainers: the names a release must carry

Four assets, with the **same names in every release** -- an updater in a shop's old copy cannot be
told a new file name:

| Asset | What it is |
|---|---|
| `Bookself.exe` | the Windows program, unsigned |
| `Bookself-setup.exe` | the per-user installer, for first installs only |
| `SHA256SUMS` | `sha256sum` output for the file above, read by the updater |
| `version.txt` | three numbers and a newline; what the daily check reads |

The release workflow (`.github/workflows/release.yml`) writes all four. `version.txt` is read from
`${GITHUB_REF_NAME}` with the `v` removed, so the tag is the only place the version is typed.

## Where it lives

`crates/bookself-app/src/update.rs` -- no egui in it, so the version arithmetic, the checksum
reading, the day's wait and the state of a download are all tested without a window (seven tests),
including the published SHA-256 of `abc`: if that ever stops matching, nothing the window downloads
can be trusted again. The screen half is `settings.rs` (the row) and `gui.rs` (the threads, the
swap, the restart).
