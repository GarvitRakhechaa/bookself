# Building the Windows installer

The beta ships as one file: `Bookself-<version>-setup.exe`. It installs for the
current user, asks for no administrator rights, and uninstalling it leaves every
rupee of bookkeeping exactly where it was.

## What you need

| Tool | Why | Get it |
|---|---|---|
| Rust toolchain | builds the binary | `scripts\setup-windows.ps1 -Install` |
| Visual Studio Build Tools | the MSVC linker | link printed by the setup script |
| Inno Setup 6.3 or newer | compiles the `.exe` installer | `winget install JRSoftware.InnoSetup` |

Everything except the installer itself already works with the plain toolchain: if Inno
Setup is missing, the build script still produces `target\release\bookself.exe` and
prints how to get the installer next time.

## Build it

```powershell
cd C:\Dev\bookself
powershell -ExecutionPolicy Bypass -File .\scripts\build-installer.ps1
```

Output:

```
== Version
   [ok]   Bookself 0.9.0
== Release build
   [ok]   C:\Dev\bookself\target\release\bookself.exe (12,345 KB)
== Inno Setup
   [ok]   C:\Program Files (x86)\Inno Setup 6\ISCC.exe
== Installer
   [ok]   Bookself-0.9.0-setup.exe  (4.3 MB)
```

The script reads the version from the workspace `Cargo.toml`, so the installer name
cannot drift from the binary it contains.

Windows PowerShell 5.1 is enough -- PowerShell 7 (`pwsh`) is **not** needed. The
release workflow uses `pwsh` only because GitHub's runners ship it.

Every script here is plain ASCII on purpose. 5.1 reads a BOM-less UTF-8 file as ANSI, so
a typographic dash in a message decodes to a curly quote, 5.1 treats that as a string
delimiter, and the whole script fails to parse. CI enforces it with the **Scripts stay
ASCII** job.

Already built? Skip the compile step and point at an existing target:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build-installer.ps1 -SkipBuild
powershell -ExecutionPolicy Bypass -File .\scripts\build-installer.ps1 `
    -SkipBuild -TargetDir target\x86_64-pc-windows-msvc\release
```

## Install it

Double-click `dist\Bookself-0.9.0-setup.exe`.

1. Licence page (Apache-2.0), then a folder — `%LOCALAPPDATA%\Programs\Bookself` by
   default. No UAC prompt appears, because nothing outside your own profile is touched.
2. Optional desktop shortcut, optional "Start Bookself" at the end.
3. Start menu gets **Bookself**, **Getting started**, **Uninstall Bookself**.

Silent install, for a scripted rollout:

```powershell
.\Bookself-0.9.0-setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
```

## Where things end up

| Thing | Path |
|---|---|
| Program | `%LOCALAPPDATA%\Programs\Bookself\bookself.exe` |
| Docs shipped alongside | `…\Bookself\docs\` |
| **Books** | `%APPDATA%\Bookself\books.db` |
| Backups | `%APPDATA%\Bookself\backups\` |
| Exports (CSV/JSON) | `%APPDATA%\Bookself\exports\` |
| Crash logs | `%APPDATA%\Bookself\logs\` |
| Installer log | `%TEMP%\Setup Log*.txt` |

The Settings screen in the app shows the same paths and opens them in Explorer.

## Uninstall

Settings → Apps → **Bookself** → Uninstall, or the Start menu entry. The program folder
goes; **`%APPDATA%\Bookself` stays** — books, backups and exports are user data, not
program files. To wipe everything as well:

```powershell
Remove-Item -Recurse -Force "$env:APPDATA\Bookself"
```

## Upgrades

Run the newer installer over the old one. The `AppId` in `installer\bookself.iss` is
fixed, so Windows treats it as an upgrade: the old program files are replaced and the
data folder is untouched. Take a backup first anyway — the Backup tab has a button.

## Portable use

Copy `bookself.exe` anywhere (a pen drive, a OneDrive folder) and run it. The books
still default to `%APPDATA%`; point them elsewhere with an environment variable:

```powershell
$env:BOOKSELF_DB = "E:\books\shop.db"
.\bookself.exe
```

## Code signing

The beta installer is unsigned, so Windows SmartScreen shows
"Windows protected your PC" the first time. **More info → Run anyway** gets past it.
That banner is expected for an unsigned build, not a sign of damage.

To sign properly, add one line to the `[Setup]` section and export the certificate
password first:

```
SignTool=signtool sign /fd sha256 /tr http://timestamp.digicert.com /td sha256 $f
```

```powershell
$env:BOOKSELF_SIGN_PASSWORD = "..."
iscc /Ssigntool="signtool.exe" installer\bookself.iss
```

A code-signing certificate is the only part of this pipeline that costs money; the
build itself does not need one.

## Continuous integration

`.github/workflows/release.yml` already builds a binary for Windows, macOS and Linux on
every `v*.*.*` tag. The Windows job now also installs Inno Setup, runs this same script
against the freshly built target, and attaches `Bookself-<version>-setup.exe` to the
GitHub release. A `workflow_dispatch` run without publishing is available for testing:

```powershell
git tag -s v0.9.0 -m "v0.9.0"
git push origin v0.9.0
```

The verify job refuses to publish when the tag, `Cargo.toml` and `CHANGELOG.md` disagree.
The whole recipe -- the gate, the tag, and what to do when a run goes red -- is in
[releasing.md](releasing.md).

## Troubleshooting

| Symptom | Cause and fix |
|---|---|
| `missing …\bookself.exe` | the build was skipped and nothing was there; drop `-SkipBuild` |
| `Inno Setup failed (exit 1)` | read the message above it — usually a path in `[Files]` or a missing `LICENSE` |
| `ISCC.exe` not found although Inno is installed | it may live per-user: `%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe`; the script checks that too |
| SmartScreen blocks the download | expected for unsigned builds; see **Code signing** |
| Antivirus deletes the installer | a fresh, unsigned, self-extracting `.exe` is a common false positive; submit it, or build from source |
| App starts, window closes at once | a crash log lands in `%APPDATA%\Bookself\logs\crash-*.log`; attach it to the issue |
| `LINK : fatal error LNK1181` while building | Visual Studio Build Tools are missing — rerun `scripts\setup-windows.ps1` |
| `Unexpected token 'build' in expression`, and odd characters like `â€”` in the error text | the script carries a non-ASCII byte (saved as UTF-8 without BOM). Re-save it as ASCII; see the note under **Build it** |
