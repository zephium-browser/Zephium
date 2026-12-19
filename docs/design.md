# Design

How Zephium looks, moves and behaves. Every builder reads this before touching
an interface file.

Every number is in one place, `crates/zephium-ui/src/look.toml`: each colour,
size, corner, line and duration beside what it is for. `zephium_ui::tokens`
reads it, `zephium_ui::parts` is everything a screen is built from, and
`cargo run -p zephium-ui --example look -- --live` opens a window that follows
the file as it is saved. This page says why; it repeats no numbers. The modules
from before the look, named in `zephium-ui/src/lib.rs`, only serve screens that
have not moved over yet.

Zephium has its own look. The goal is a premium, polished product. Where
someone else has solved a thing best, learn from it or take the idea whole.

## Principles

1. **Quiet by default.** Neutral surfaces, colour only for meaning: links and
   states. What is chosen is marked by tone and by a neutral ring. No colour
   gradients, glows, sparkles, emoji or "living" colour. The agent is shown by
   what it does: its status, the pages it reads, its results.
2. **The system decides what it already knows.** Window controls, light or
   dark, reduced motion and reduced transparency come from the platform at
   runtime. The look itself is ours and the same on macOS and Windows.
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

Geist, which comes with the app, in three weights and seven steps
(`tokens::text`). Steps differ by weight and ink as well as size, never by size
alone. Prose that is read, in an answer, has its own step. Secondary words use
the secondary ink, not smaller type.

## Shape and space

- What is pressed or slid is round to its ends. What holds a line of content or
  a page has soft corners. A shape inside another shares its centre:
  `radius::inner(outer, inset)`.
- The window is one sheet of material. The sidebar lies in it; the canvas is
  one solid panel raised from it, with the field in its top edge. Nothing else
  divides the window.
- Everything on the top line shares the closed field's middle: the window's
  buttons, the sidebar's button, the title, the page's controls.
- Rows, menus and the field carry one row height each. A heading starts on the
  edge its rows' words or icons start on.

## Colour and light

- Four grounds, from far to near: the canvas, the window's material, what is
  raised, what lies over everything. Nearer is lighter in the dark.
- Edges carry depth. Light stands at the upper left: a raised edge is bright
  there and falls away, a sunken one the other way round (`material::Edge`).
  Shadows lean the same way and belong to cards, controls and overlays only.
- Light is its own design, not the dark one turned round: paper, white near
  edges and soft shade.
- Accent is for links. Good, waiting and bad are for states. Nothing else has
  colour but people's pages, pictures and site marks.
- The material must look right with nothing behind it: where the system shows no
  blurred desktop, or transparency is reduced, it is a solid tone.

## Cards

- A page, a note, a picture and a file are the same raised card; a page shows
  its site's mark and title at its head at every distance. Far away, words too
  small to read become bars, then go.
- A card in the hand lifts and stays where it is let go. The pointer brightens
  its edge; what is chosen has a neutral ring. Nothing is added to the card.
- A group is a name over its first row, with no tray. A line runs from a page
  to the pages opened from it.
- The view follows a run until the person moves it, then never again during
  that run.
- A page is live by its size on screen, never by the zoom alone. The page a run
  needs stays live while its workspace is shown, wherever the view is. A page
  with a sign-in is never read unseen: the run asks for it in Needs you.

## Today

- The day is a sheet that lies on Today's canvas, left of where the first card
  goes. It moves and grows with the canvas, so what is opened lands beside it
  and nothing is lost.
- It says only what is there: what needs the person, today's tasks, what was
  finished with its result, and the last workspaces as small boards. A part with
  nothing in it is left out, never filled with an example or a number.
- The examples of a first day are shown only while there is nothing else.
- `shell::day::plan` says where everything lies. Drawing, arrow keys and the view
  use the same places.

## Icons

Solar, one drawn weight everywhere, whatever the size, matched to the words
beside it and centred on them. `sign::Sign` names each by its meaning. An icon
has the ink of its words; only states and site marks have colour.

## Motion

- Typing, caret, focus, keyboard selection and presses answer on the next
  frame. The pointer warms a thing quickly and leaves it slowly.
- Things that move use a critically damped spring that keeps its speed when it
  is sent elsewhere, so every movement can turn back from where it is
  (`zephium_ui::movement`). A sliding piece is led by one side, so it stretches
  on its way, and the light on its edge turns with it.
- Leaving is faster than coming. One menu after another takes its place at
  once.
- At rest nothing asks for a frame. A working agent redraws its own mark and
  nothing else.
- Reduced motion takes away travel, lift and turning; short fades stay.

### Between canvas and page

- The view and the card that opens are one spring (`zephium-canvas`, `travel`).
  It starts on the press, waits for nothing, and keeps its speed when it is
  turned round. With less movement everything is in its place at once.
- A live page stays live on the way. It keeps its layout and is only drawn
  larger or smaller (`Placement::laid`), so never set a new scale while the view
  moves.
- At rest the page is laid out anew. Its size and scale reach the screen one
  after the other, so on macOS a picture of it lies over it until both have.
  Windows has no such picture yet.
- What lies on the canvas beside its cards (the day, a search, an answer, the
  name, the zoom) goes and comes with the opening (`Shell::beside_card`), never
  at its ends. The field is free again on the press that leaves a page.
- The view settling never takes the keyboard from who is typing.
- A second page comes in over the first from its side (`page/beside.rs`,
  `Sides`). Neither is laid out anew on the way; both are once they lie still.
- Live pages reach the screen a frame before what is drawn around them. What
  has to fit them exactly on the way is part of the page (`Placement::under`).
- A workspace comes in from its side of the list.
- A workspace keeps the pictures of its cards while another is shown, so its
  small board shows it as it was left.

## Interaction

- Escape closes the innermost transient thing and returns focus to its opener.
  On an open page the page gets Escape first.
- Menus and the command palette open instantly with focus ready for the first
  key. Shortcuts show in `⌃⌥⇧⌘` order.
- Drafts survive Escape, switching and relaunch, per place they were typed.
- Ask before outward or irreversible actions only, naming the destination and
  the effect.

## Agent runs

One identity per run across its card, the island, the sidebar and Needs you.
States are distinct and named: Starting, Working, Waiting for you, Stopping,
Stopped, Failed, Done. While working, the island at the foot of the canvas shows
the current action in plain words; the field never speaks of a run. Output streams into stable blocks; the
reader's scroll position is kept when they scroll up, with Jump to latest.
Stop shows Stopping at once and then says what was finished and what was kept.

## Checking a change

1. Open the look window (`cargo run -p zephium-ui --example look -- --live`) and
   look at every part the change touches, light and dark. Without `--live` it
   writes a picture of every part and state and quits.
2. Run `scripts/check-app.sh` and look at the pictures at full size.
3. Record motion for anything that moves, including a reversal mid-flight and
   reduced motion.
4. Run `scripts/lint-ui.sh`: no raw colours, sizes or durations in feature
   code, no unnamed controls.
5. Report what ran on which host. Windows not run is written as not run.
