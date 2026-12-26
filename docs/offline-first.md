# Offline-first: your books are yours

Bookself is built on one promise: **your books live on your computer, and the app
works with the internet cable unplugged.**

That is not a marketing line — it is enforced by the code, the dependencies and the CI.

## What "offline-first" means here

| Guarantee | How it is true |
|---|---|
| No account, no login | There is no server. The app never asks who you are. |
| No network calls | `bookself-core` has no HTTP client in its dependency tree; a CI job fails the build if a UI or network dependency is added to the engine. |
| No telemetry | Nothing is counted, sampled or reported anywhere. |
| Works on a shop PC without internet | Everything needed is in the binary and one SQLite file. |
| Data is portable | Standard SQLite file + JSON export. Any tool that reads SQLite can read your books. |
| No lock-in or licence key | Apache-2.0; the data format is documented in `crates/bookself-core/src/schema.sql`. |

## Where your data lives

| Platform | Database | Backups |
|---|---|---|
| Windows | `%APPDATA%\Bookself\books.db` | `%APPDATA%\Bookself\backups\` |
| macOS | `~/Library/Application Support/Bookself/books.db` | `…/Bookself/backups/` |
| Linux | `~/.local/share/bookself/books.db` | `~/.local/share/bookself/backups/` |

The app never writes into its own installation folder (`C:\Program Files` is often not
writable, and a macOS `.app` bundle is read-only).

**Keeping books elsewhere** — a pen drive, a synced folder (OneDrive/Dropbox/Nextcloud),
a network share — is supported: set `BOOKSELF_DATA_DIR` to that folder. Bookself does not
sync anything itself; if you point it at a synced folder, note that SQLite over a cloud
sync service is only safe when **one computer** has it open at a time.

## Backups

- Created with SQLite's `VACUUM INTO`, which writes a consistent, fully checkpointed
  copy even while the app is running. **Never copy `books.db` by hand** while the app is
  open: with WAL enabled, recent transactions may still be in `books.db-wal`.
- Named `books-YYYY-MM-DD-HHMMSS.db`, newest 10 kept (rotation is configurable in code:
  `backup::DEFAULT_KEEP`).
- One-click restore from the app, and always reversible: before replacing anything,
  the current file is copied to `books-before-restore-<timestamp>.db`, and stale
  `-wal`/`-shm` sidecars are removed (the classic way a naive restore corrupts a WAL
  database).

### Recommended habit

1. Let the app back up automatically on start (Phase 2 default).
2. Once a week, copy the newest backup to a second place: pen drive, another disk, or a
   private git repo of your own.
3. Before any upgrade, take a manual backup.

## Restoring

1. Open Settings → Backups in the app (Phase 2), pick a file, confirm.
2. Or, from a terminal with the app closed:
   ```bash
   # stop Bookself first
   cp "%APPDATA%\Bookself\books.db" "%APPDATA%\Bookself\books-manual-copy.db"   # safety
   cp "%APPDATA%\Bookself\backups\books-2026-12-26-101500.db" "%APPDATA%\Bookself\books.db"
   ```
3. Reopen the app and run **Check my books** (`integrity::doctor`).

## Health checks

`integrity::doctor()` verifies, read-only:

1. SQLite's own `integrity_check` (file corruption).
2. Foreign keys and orphan entry lines.
3. Every voucher's debits equal its credits — the invariant everything rests on.
4. No vouchers with fewer than two lines.
5. The company's trial balance tallies.
6. Voucher numbers are unique per type.

If any check fails, the app tells you what failed and points at the affected vouchers
rather than silently continuing.

## Deliberate limits

- **No multi-user editing over a network share.** SQLite supports it poorly; concurrent
  writes from two machines on a share can corrupt or lock. One file, one machine at a time.
- **No automatic cloud backup.** Out of scope by design (see non-goals in the roadmap).
- **No encryption at rest** yet. If the laptop is shared, use OS-level disk encryption
  (BitLocker/FileVault/LUKS). SQLCipher is a possible future option.
