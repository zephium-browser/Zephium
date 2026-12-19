# Design

How Zephium looks, moves and behaves. Every builder reads this before touching
an interface file. Numbers are measured and dated; change one only with a new
measurement.

> **The look is in `crates/zephium-ui/src/look.toml`**: every colour, size,
> corner, line and duration, each beside what it is for. `tokens.rs` reads it,
> and `cargo run -p zephium-ui --example look -- --live` opens a window that
> follows the file as it is saved. Screens use `zephium_ui::parts`.
>
> Where the type, geometry, colour, material, icon and motion sections below
> say something else, they describe the screens that have not moved over yet;
> `zephium-ui/src/lib.rs` names them. The principles, interaction, agent-run
> and checking sections stand.

Zephium has its own look. The goal is a premium, polished product. Where
someone else has solved a thing best, learn from it or take the idea whole.

## Principles

1. **Quiet by default.** Neutral surfaces, one accent, colour only for meaning:
   selection, links, states. No gradients, glows, sparkles, emoji or
   "living" colour. The agent is shown by what it does: its status, the pages
   it reads, its results.
2. **The system decides what it already knows.** Accent, focus ring, window
   controls, text size, reduced motion, reduced transparency and high contrast
   come from the platform at runtime.
3. **Every state is designed.** Empty, one, many, long names, loading, slow,
   failed, offline, stopped, light, dark, narrow, wide, keyboard only, reduced
   motion, macOS and Windows. A component is not done until each one is drawn.
4. **Instant where the hand is.** Typing, caret, key repeat, hover, focus and
   keyboard selection change on the next frame. Motion is only for showing
   where something went.
5. **Truth.** Done only when the work is settled. Failures say what happened
   and what is kept.
6. **Light.** No idle redraws. One shared 30 fps clock for any loader. Nothing
   painted that is not on screen.

## Type

System font: SF Pro on macOS, Segoe UI Variable on Windows. Size / line height
in points, measured from `NSFont.preferredFont` on macOS 27.2.1, 2026-12-18.
Leave tracking to the system font.

| Token | Size / line | Use |
|---|---|---|
| `title1` | 22 / 26 | Page and answer titles |
| `title2` | 17 / 22 | Section titles in an answer |
| `title3` | 15 / 20 | Card titles, sheet titles |
| `body` | 13 / 16 | All interface text, sidebar rows, menus |
| `callout` | 12 / 15 | Supporting text under a row or title |
| `subhead` | 11 / 14 | Section headers (Semibold), help tags |
| `footnote` | 10 / 13 | Counts, timestamps, key hints |
| `reading` | 14 / 21 | Long answer prose only |

Weight carries hierarchy: Regular for content, Medium for the current item,
Semibold for headers. Secondary information uses `text.secondary`, never a
smaller size than `footnote`.

## Geometry

Measured from AppKit on macOS 27.2.1, 2026-12-18.

| Token | Value |
|---|---|
| Control height | 20 small, 24 regular, 28 large |
| Control padding per side | 10 small, 12 regular, 14 large |
| Menu row | 24, menu chrome 5 top and bottom, separator slot 11 |
| Sidebar row | 28 pitch, icon 16, gap 8, child indent 16, selection inset 6 |
| Window header | 52 with a toolbar; traffic lights placed from AppKit, never guessed |
| Toolbar target | 28 visual, 36 hit area, groups 8 apart |
| Inspector | 280 wide, 240 minimum |
| Spacing | 4, 8, 12, 16, 20, 24 |
| Focus ring | 2 wide, 2 offset, system focus colour |
| Popover padding | 12; sheet and alert 20; help tag 6 × 4 |

Radii start from a base of 8: window surface 12, panel 10, button 8, control
6. A nested shape uses `inner = max(minimum, outer − inset)` so corners share a
centre. Small glyph buttons get the full row height as their hit area.

## Colour

Text and lines sampled from AppKit in sRGB, 2026-12-18.

| Token | Light | Dark |
|---|---|---|
| `text.primary / secondary / tertiary / quaternary` | black 85 / 50 / 26 / 10 % | white 85 / 55 / 25 / 10 % |
| `surface.content` | `#FFFFFF` | `#1E1E1E` |
| `surface.chrome` | `#F5F5F5` | `#252525` |
| `separator` | black 10 % | white 12 % |
| `control.fill / pressed` | black 7 / 13 % | white 8 / 15 % |
| `selection.inactive` | `#DCDCDC` | `#464646` |
| `accent`, `selection.active`, `focus` | system, live | system, live |
| `positive / warning / danger` | status only, never decoration | |

On macOS read `controlAccentColor`, `selectedContentBackgroundColor` and
`keyboardFocusIndicatorColor`, and refresh when they change. On Windows use the
system accent and the high-contrast roles.

## Material and depth

- The window keeps the system frame, traffic lights and corner. Window vibrancy
  sits behind the sidebar (Mica on Windows 11). Content surfaces are opaque.
- Elevation belongs to real overlays only. Shadow `y / blur / alpha`:
  menu and popover 4 / 16 / 18 %, sheet 8 / 28 / 22 %; dark 38 % and 44 %.
  A one device-pixel edge at the separator colour outlines every overlay.
- Cards on the canvas rest flat with a 1 px separator edge; selection adds the
  accent edge, not a shadow.
- Honour Reduce Transparency: vibrancy becomes `surface.chrome`.

## Icons

Hugeicons, Stroke Rounded, on both systems. One optical size per place, stroke
weight matched to the text beside it, centred on the text's cap height. No icon
carries colour except status and brand marks.

## Motion

Named durations; no other values in feature code.

| Name | Value | Use |
|---|---|---|
| `instant` | next frame | typing, caret, key repeat, hover, keyboard selection, status changes |
| `press` | 60 in / 90 out, ease-out | pressed fill on pointer targets |
| `fade` | 90 | small text and count changes on a fixed baseline |
| `menu_in / menu_out` | 140 / 100 | menus, popovers, help tags |
| `reveal` | 140 | disclosure height, reversible from the current height |
| `select` | spring, 180 response, critical | pointer-driven tab and segment indicator |
| `pane` | spring, 220 response, critical | field opening, pane and sheet moves |
| `settle` | spring from release velocity, 220 response | drags on the canvas |

Springs keep their velocity when retargeted and stop requesting frames at rest.
Every animation can be reversed mid-flight from where it is drawn. Reduced
motion removes travel and scale and keeps fades of at most 90 ms.

## Interaction

- Escape closes the innermost transient thing and returns focus to its opener.
  On an open page the page gets Escape first.
- Menus and the command palette open instantly with focus ready for the first
  key. Shortcuts show in `⌃⌥⇧⌘` order.
- Drafts survive Escape, switching and relaunch, per place they were typed.
- Ask before outward or irreversible actions only, naming the destination and
  the effect.

## Agent runs

One identity per run across its card, the field, the sidebar and Needs you.
States are distinct and named: Starting, Working, Waiting for you, Stopping,
Stopped, Failed, Done. While working, the field shows the current action in
plain words and the pages being read. Output streams into stable blocks; the
reader's scroll position is kept when they scroll up, with Jump to latest.
Stop shows Stopping at once and then says what was finished and what was kept.

## Checking a change

1. Run the component gallery
   (`cargo run -p zephium-shell --features gallery -- --temporary --gallery`) and
   look at every state the change touches, light and dark. Add
   `--gallery-out DIR` to write one PNG per section there and quit.
2. Run `scripts/check-app.sh` and look at the pictures at full size.
3. Record motion for anything that moves, including a reversal mid-flight and
   reduced motion.
4. Run `scripts/lint-ui.sh`: no raw colours, sizes or durations in feature
   code, no unnamed controls.
5. Report what ran on which host. Windows not run is written as not run.
