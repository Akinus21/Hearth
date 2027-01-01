# Hearth

Console-style launcher for Niello Handheld: a standalone Rust + GTK4
app over the Tongs catalog. One grid for Steam games, non-Steam
shortcuts and every desktop app, driven by the gamepad.

Hearth is a front-end over the `tongs` CLI — it never edits Tongs
state files directly. The catalog, favourites, hide state, launches
and focus memory all go through `tongs catalog …`; pad-profile
actions route to the shipped profile system (`tongs profiles …`,
the per-game panel, Billet) and are never reimplemented here.

## What it does

- **Tabs** — Recent (running first, then recency) · All · Games ·
  Apps · Favourites, switched with the header strip or LB/RB
  (Ctrl+PageUp / Ctrl+PageDown).
- **Grid** — portrait tiles with capsule artwork, themed-icon
  generated tiles for apps, a Running pill and a favourite star.
  Sorts per tab (Recent / A-Z / Most played), remembered in
  `~/.local/state/hearth/state.toml`.
- **Search** — Y (F2) focuses the search entry; typing filters the
  current tab live; the OSK follows entry focus via Tongs'
  input-method bridge. Esc returns to the grid.
- **Action sheet** — Menu on a tile: Launch, Add/Remove favourite,
  Per-game settings (deep link to the per-game panel), Pad profile
  (resolved profile with Switch now / Associate / Create / Edit in
  Billet), Focus/Close window for running items, Hide from
  launcher for apps. Hidden apps are managed from the header's
  Hidden button.
- **Focus memory** — the last tab and tile are restored on open,
  persisted through `tongs catalog memory`.

## Pad story

Hearth ships with a tuned pad profile (`niello-hearth`, associated
with `org.blueak.hearth`): D-pad and left stick are arrow keys,
A / RT confirm (Return), B is back (Escape), Y focuses search (F2),
Menu opens the action sheet, LB/RB switch tabs, LT pages the grid.
Navigation is a designed grid controller with scroll-follow: the
selected tile is always fully inside the viewport. Under Generic
Desktop the same keys, mouse, and standard GTK focus on the header
controls and dialogs all work.

B at the top level returns focus to the previous window (niri);
Hearth stays resident, and a second `hearth` invocation activates
the running instance.

## Build

```
cargo build --release
cargo test
```

Requires GTK 4 development libraries (`libgtk-4-dev`).
`HEARTH_TONGS` overrides the `tongs` binary path for testing.

## Install (Niello Handheld)

```
brew install akinus21/tap/hearth
```
