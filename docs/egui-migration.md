# Moving egui: 0.33 to 0.38 (and the next one)

The window is built on `eframe` 0.33. Dependabot has since asked for **0.38.1**, and that
pull request is closed on purpose. This file is why, and what taking it will actually cost,
so the next person does not spend an evening discovering it.

## Why it is not a bump

egui is a 0.x library, so **every minor release is allowed to break the API** and most of
them do. 0.33 → 0.38 is five of those in a row, in one pull request that touches 431 lines
of `Cargo.lock` and one line of `Cargo.toml`. The Dependabot diff looks tiny and the
compiler then disagrees with every screen.

What this app leans on (counted, not guessed):

| API | Uses | Risk |
|---|---|---|
| `egui::TextEdit` (`.hint_text`, `.desired_width`, `singleline`) | 47 | low — stable shape |
| `egui::Ui` methods (`horizontal`, `grid`, `separator`, `monospace`) | 44 | low |
| `egui::Grid` | 32 | low |
| `egui::ComboBox` | 16 | low |
| `egui::Color` | 17 | medium — the colour type moved between versions more than once |
| `egui::FontData` / `FontDefinitions` (`fonts.rs`) | 6 | **high** — `font_data` became `Arc<FontData>` and the constructors changed |
| `egui::ViewportBuilder` / `ViewportCommand` | 2 | medium — new fields appear every release |

So the honest size of it: **one file decides whether it is an afternoon or a week**, and that
file is `crates/bookself-app/src/fonts.rs`. If the borrowed-Devanagari font still loads, the
rest is mechanical; if it does not, Hindi is broken and the release is blocked.

## How to take it, when we take it

Do it in its own branch and its own patch, with the compiler in the loop:

```powershell
cargo update -p eframe --precise 0.38.1        # or edit the version and let cargo resolve
cargo check -p bookself-app --features gui     # the first twenty errors, not the first one
```

Then fix in this order, because each step unblocks the next:

1. `fonts.rs` — `FontData`/`FontDefinitions`, the `Arc` if it is still there, and the
   Devanagari fallback test (`a_hindi_shop_gets_a_hindi_sheet`).
2. The window's frame: `ViewportBuilder`, the remembered window size, `ViewportCommand`.
3. Colours and spacing, one screen at a time.
4. The thirteen screens, by hand, because a green `cargo check` has never once meant a
   window that works:

   Dashboard · Books · Reports · Vouchers · Entry · Returns · Items · Orders & challans ·
   Bank · Ledgers · GSTR · Settings · My shop

Acceptance before the patch lands, the usual rule: `cargo clippy --workspace --all-targets
--all-features -- -D warnings` clean, **387 tests green**, `cargo check --locked` green, and
a Hindi bill printed from the window on a machine with Nirmala UI.

## What is pinned meanwhile

`dependabot.yml` ignores **major and minor** updates for `eframe` only. Patch releases
(0.33.x) still arrive, and every other crate is untouched -- the engine's own dependencies are
small and boring, which is the point of the last release: `rusqlite`, `serde`, `serde_json`
and `tempfile`, and nothing else.
