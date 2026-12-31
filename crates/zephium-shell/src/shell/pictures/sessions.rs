//! Coding agents at work in one workspace, told through the types the real
//! ones are told in.

use super::*;
use crate::model::{Ask, Intent, Open, Origin};
use crate::shell::sessions::Work;
use zephium_host::cards::outside::protocol::{
    self as agent, AttachmentKind, AttachmentRef, FileChangeKind, FileDiff, Item, ItemBody, ItemId,
    ItemStatus, OptionKind, Request, RequestId, RequestKind, RequestOption, SessionEvent, State,
    TurnId, TurnOutcome,
};

/// Tells one piece of work, one thing after the other.
pub(super) struct Teller {
    pub work: Work,
    seq: u64,
    turn: u32,
}

impl Teller {
    fn new(card: CardId, provider: agent::Provider, title: &str, model: &str) -> Self {
        Self::within(card, provider, title, model, "opening-site")
    }

    pub fn within(
        card: CardId,
        provider: agent::Provider,
        title: &str,
        model: &str,
        folder: &str,
    ) -> Self {
        let mut work = Work::new(card, &provider, title, folder);
        let named = |all: &[&str]| {
            let each = all.iter();
            each.map(|m| agent::ModelChoice {
                id: (*m).into(),
                label: (*m).into(),
            })
            .collect::<Vec<_>>()
        };
        work.take(&SessionEvent::Started {
            native: agent::NativeId("told".into()),
            parent: None,
            model: Some(model.into()),
            mode: None,
            capabilities: agent::Capabilities {
                steer: true,
                models: named(&[model, "Another one"]),
                efforts: vec!["low".into(), "medium".into(), "high".into()],
                modes: vec![agent::Mode {
                    id: agent::ModeId("ask".into()),
                    label: "Asks first".into(),
                }],
                ..Default::default()
            },
        });
        work.mode = "Asks first".into();
        Self {
            work,
            seq: 0,
            turn: 0,
        }
    }

    pub fn turn(&self) -> TurnId {
        TurnId(self.turn.to_string())
    }

    pub fn state(&mut self, state: State) -> &mut Self {
        self.work.take(&SessionEvent::State(state));
        self
    }

    pub fn put(&mut self, status: ItemStatus, body: ItemBody) -> &mut Self {
        self.seq += 1;
        self.work.take(&SessionEvent::Item(Item {
            id: ItemId(self.seq.to_string()),
            turn: self.turn(),
            seq: self.seq,
            rev: 0,
            status,
            body,
            parent: None,
        }));
        self
    }

    fn knows(&mut self, known: agent::Known) -> &mut Self {
        self.work.take(&SessionEvent::Known(known));
        self
    }

    /// A helper it sent, with what that one read and said to it.
    fn sends(&mut self, status: ItemStatus, label: &str, files: &[&str], said: &str) -> &mut Self {
        let label = label.into();
        self.put(
            status.clone(),
            ItemBody::Subagent {
                label,
                parent: None,
            },
        );
        let parent = Some(Box::new(ItemId(self.seq.to_string())));
        let reads = files.iter().map(|file| ItemBody::Tool {
            server: None,
            name: "Read".into(),
            input: format!(r#"{{"file_path":"{file}"}}"#),
            result: String::new(),
            error: false,
        });
        let said = (!said.is_empty()).then(|| ItemBody::Agent {
            markdown: said.into(),
        });
        for body in reads.chain(said).collect::<Vec<_>>() {
            self.seq += 1;
            self.work.take(&SessionEvent::Item(Item {
                id: ItemId(self.seq.to_string()),
                turn: self.turn(),
                seq: self.seq,
                rev: 0,
                status: status.clone(),
                body,
                parent: parent.clone(),
            }));
        }
        self
    }

    pub fn done(&mut self, body: ItemBody) -> &mut Self {
        self.put(ItemStatus::Done, body)
    }

    pub fn asks(&mut self, words: &str, given: &[(&str, AttachmentKind)]) -> &mut Self {
        self.turn += 1;
        let turn = self.turn();
        self.work
            .take(&SessionEvent::TurnStarted { turn: turn.clone() });
        self.state(State::Working { turn });
        self.done(ItemBody::User {
            text: words.into(),
            attachments: given
                .iter()
                .map(|(label, kind)| AttachmentRef {
                    id: (*label).into(),
                    kind: kind.clone(),
                    label: (*label).into(),
                })
                .collect(),
            handoff: None,
        })
    }

    pub fn says(&mut self, words: &str) -> &mut Self {
        self.done(ItemBody::Agent {
            markdown: words.into(),
        })
    }

    pub fn writes(&mut self, words: &str) -> &mut Self {
        self.put(
            ItemStatus::Running,
            ItemBody::Agent {
                markdown: words.into(),
            },
        )
    }

    pub fn reads(&mut self, files: &[&str]) -> &mut Self {
        for file in files {
            self.done(ItemBody::Tool {
                server: None,
                name: "Read".into(),
                input: format!(r#"{{"file_path":"{file}"}}"#),
                result: String::new(),
                error: false,
            });
        }
        self
    }

    pub fn runs(&mut self, status: ItemStatus, command: &str, out: &str, ms: u64) -> &mut Self {
        let over = status != ItemStatus::Running;
        self.put(
            status,
            ItemBody::Command {
                command: command.into(),
                cwd: "/Users/ada/code/opening-site".into(),
                output_tail: out.into(),
                exit_code: over.then_some(0),
                duration_ms: over.then_some(ms),
            },
        )
    }

    pub fn changes(&mut self, files: &[(&str, FileChangeKind, &str)]) -> &mut Self {
        let files = files.iter().map(|(path, kind, diff)| {
            let count = |mark: char| {
                let lines = diff.lines().filter(|l| l.starts_with(mark));
                lines.count() as u32
            };
            FileDiff {
                path: (*path).into(),
                kind: kind.clone(),
                diff: (*diff).into(),
                added: count('+'),
                removed: count('-'),
            }
        });
        self.done(ItemBody::FileChange {
            files: files.collect(),
        })
    }

    pub fn ends(&mut self) -> &mut Self {
        let turn = self.turn();
        self.work.take(&SessionEvent::TurnEnded {
            turn,
            outcome: TurnOutcome::Completed,
        });
        self.state(State::Ready { awake: true })
    }

    pub fn wants(&mut self, kind: RequestKind, options: &[(&str, OptionKind)]) -> &mut Self {
        let turn = Some(self.turn());
        self.state(State::NeedsYou { turn });
        self.work.asks(
            Request {
                id: RequestId("1".into()),
                item: None,
                kind,
                options: options
                    .iter()
                    .enumerate()
                    .map(|(i, (label, kind))| RequestOption {
                        native: i.to_string(),
                        label: (*label).into(),
                        kind: kind.clone(),
                    })
                    .collect(),
            },
            Some(std::path::Path::new("/Users/ada/code/opening-site")),
        );
        self
    }
}

const PAGE: &str = "\
@@ -1,24 +1,46 @@
-import { useState } from \"react\";
+import { useEffect, useState } from \"react\";
+import { holdSeats, type Seat } from \"@/lib/seats\";
 import { Poster } from \"@/components/poster\";

-export default function Booking() {
-  const [seats, setSeats] = useState([]);
+/** How long seats are kept while the form is filled in. */
+const HOLD = 10 * 60;
+
+export default function Booking({ evening }: { evening: string }) {
+  const [seats, setSeats] = useState<Seat[]>([]);
+  const [taken, setTaken] = useState<Seat | null>(null);

   return (
     <main className=\"mx-auto max-w-3xl px-6 py-20\">
-      <h1>Book your seats</h1>
+      <h1 className=\"text-balance\">Seats for the opening</h1>
       <Poster evening={evening} />
@@ -52,9 +74,18 @@ export default function Booking() {
   async function book(form: FormData) {
-    const answer = await fetch(\"/api/book\", { method: \"POST\", body: form });
-    if (!answer.ok) throw new Error(\"failed\");
+    const held = await holdSeats(seats, HOLD);
+    // Somebody was faster. Keep every word that was typed.
+    if (held.taken) {
+      setTaken(held.taken);
+      return;
+    }
+    const answer = await fetch(\"/api/book\", { method: \"POST\", body: form });
     router.push(`/booked/${await answer.text()}`);
   }
";

const SEATS: &str = "\
+import { database } from \"@/lib/database\";
+
+export type Seat = { row: string; number: number };
+
+/** Keeps seats for a while, or says which of them is gone. */
+export async function holdSeats(seats: Seat[], seconds: number) {
+  const until = new Date(Date.now() + seconds * 1000);
+  return database.transaction(async (at) => {
+    const free = await at.seats.lock(seats);
+    const taken = free.find((seat) => seat.until > new Date());
+    if (taken) return { taken };
+    await at.seats.hold(seats, until);
+    return { until };
+  });
+}
";

const PHOTOS: &str = "\
@@ -31,3 +31,5 @@ export async function resize(photo: File, wide: number) {
   const picture = await read(photo);
-  return picture.resize(wide).save();
+  // Phones say how they were held. It is gone once the picture is saved.
+  const upright = picture.turn(await held(photo));
+  return upright.resize(wide).save();
 }
";

const MORE: &str = "@@ -8,4 +8,9 @@\n   seats Seat[]\n-  mail String\n+  mail String\n+  until DateTime?\n+  @@index([until])\n }\n";

fn booking(card: CardId) -> Teller {
    let mut t = Teller::new(
        card,
        agent::Provider::Claude,
        "Booking page for the opening",
        "Opus 5.6",
    );
    t.work.effort = "High".into();
    let offer = |name: &str, about: &str| agent::Offer {
        name: name.into(),
        about: about.into(),
        skill: false,
    };
    t.knows(agent::Known::Offered(vec![
        offer("review", "Looks over what was changed"),
        offer("release-notes", "Writes what is new, from the last tag on"),
        offer("init", "Writes down how this project works"),
        offer("security-review", "Looks for ways in, in what was changed"),
    ]));
    t.asks(
        "Build the booking page from Ada’s note. Keep the look of the poster, and never lose what somebody typed.",
        &[("Opening night", AttachmentKind::Selection), ("Poster.png", AttachmentKind::Image)],
    )
    .says("I’ll read the note and how the other pages are built first.")
    .reads(&[
        "/x/app/page.tsx",
        "/x/app/layout.tsx",
        "/x/components/poster.tsx",
        "/x/lib/database.ts",
        "/x/prisma/schema.prisma",
        "/x/notes/opening-night.md",
    ])
    .done(ItemBody::Search {
        query: "seats".into(),
    })
    .says(
        "The poster’s type and its two colours are already tokens, so the page can use them as they are. Seats have no way to be held yet. I’ll add that before the form, or two people could book the same chair.",
    )
    .changes(&[
        ("app/booking/page.tsx", FileChangeKind::Update, PAGE),
        ("lib/seats.ts", FileChangeKind::Add, SEATS),
    ])
    .runs(ItemStatus::Done, "pnpm typecheck", "", 8_200)
    .changes(&[
        ("prisma/schema.prisma", FileChangeKind::Update, MORE),
        ("app/booking/seats.test.ts", FileChangeKind::Add, SEATS),
    ])
    .runs(ItemStatus::Running, "pnpm test booking", "", 0)
    .writes(
        "The page is there, and it holds seats for **ten minutes** while somebody fills in the form. If a chair is taken in the meantime, the form stays as it is and only that chair is asked for again.\n\nWhat I’m checking now:\n\n- two people who press *Book* in the same second\n- a form that is left open over night\n- going back from `/booked` with the",
    );
    t
}

fn guests(card: CardId) -> Teller {
    let mut t = Teller::new(
        card,
        agent::Provider::Codex,
        "Move the guest list to the new database",
        "GPT-6.3",
    );
    t.asks("Move the guest list over. Nobody may get lost on the way.", &[])
        .reads(&["/x/lib/guests.ts", "/x/lib/database.ts"])
        .changes(&[("scripts/move-guests.ts", FileChangeKind::Add, SEATS)])
        .writes("All 412 guests are read. I compare each one with the old list before the old one is switched off.")
        .runs(ItemStatus::Running, "node scripts/move-guests.ts --check", "", 0);
    t
}

fn photos(card: CardId) -> Teller {
    let mut t = Teller::new(
        card,
        agent::Provider::Acp {
            preset_or_custom: "gemini".into(),
        },
        "Photos that load sideways",
        "Gemini 3.5 Pro",
    );
    t.asks(
        "Some photos from last year lie on their side. Find out why.",
        &[],
    )
    .reads(&["/x/lib/photos.ts", "/x/public/lisbon.jpg"]);
    let dir = PathBuf::from(std::env::var("ZEPHIUM_PAGES").unwrap_or_default());
    if let Ok(bytes) = std::fs::read(dir.join("belem.png")) {
        let item = ItemId(t.seq.to_string());
        let mime = "image/png".into();
        t.knows(agent::Known::Pictures {
            item,
            pictures: vec![agent::Picture::Bytes { mime, bytes }],
        });
    }
    let turn = t.turn();
    t.knows(agent::Known::Point {
        turn,
        point: "1".into(),
    });
    t.runs(ItemStatus::Done, "pnpm test photos", "", 6_000)
        .changes(&[("lib/photos.ts", FileChangeKind::Update, PHOTOS)])
        .says("Phones write down how they were held, and the resizer threw that away. It is read first now. All **38** photos of the opening stand upright, and there is a test with one of them.")
        .ends();
    t
}

fn mail(card: CardId) -> Teller {
    let mut t = Teller::new(
        card,
        agent::Provider::Claude,
        "The mail after a booking",
        "Opus 5.6",
    );
    t.asks(
        "Write the mail people get after they booked. Short, with the date for their calendar.",
        &[],
    )
    .reads(&["/x/app/booking/page.tsx", "/x/lib/mail.ts"])
    .changes(&[("emails/booked.tsx", FileChangeKind::Add, SEATS)])
    .says("The mail is written. I’d like to see it in a real inbox before I call it finished.")
    .wants(
        RequestKind::Command {
            command: "pnpm mail:send --to ada@example.org --template booked".into(),
            cwd: "/Users/ada/code/opening-site".into(),
            reason: Some("It sends one mail, to you and nobody else.".into()),
            alone: true,
        },
        &[
            ("Allow once", OptionKind::AllowOnce),
            (r#"Allow for session · [{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"pnpm mail:send:*"}],"behavior":"allow","destination":"session"}]"#, OptionKind::AllowSession),
            ("Deny", OptionKind::Deny),
            ("Deny and stop", OptionKind::DenyAndStop),
        ],
    );
    t
}

fn review(card: CardId) -> Teller {
    let mut t = Teller::new(
        card,
        agent::Provider::Codex,
        "Second look at the booking page",
        "GPT-6.3",
    );
    t.asks("Look over what Claude Code did on the booking page.", &[])
        .reads(&["/x/app/booking/page.tsx", "/x/lib/seats.ts"])
        .says("I look at the form and at how seats are held at the same time.")
        .sends(
            ItemStatus::Done,
            "Can two people hold one seat?",
            &["/x/lib/seats.ts", "/x/lib/database.ts", "/x/prisma/schema.prisma"],
            "No. The lock is taken inside one transaction, so the second one is told which seat is gone.",
        )
        .sends(
            ItemStatus::Running,
            "What the form does with a slow answer",
            &["/x/app/booking/page.tsx", "/x/app/booking/form.tsx"],
            "",
        )
        .runs(ItemStatus::Running, "rg holdSeats app", "", 0);
    t
}

pub(super) fn look(shots: &mut Shots, camera: Camera) -> anyhow::Result<()> {
    shots.bench.update(|s, _, cx| {
        s.canvas
            .update(cx, |c, cx| c.frame_view(camera, Duration::ZERO, cx));
    })
}

/// Puts a card on the canvas and says which it is.
pub(super) fn put(shots: &mut Shots, content: Open, at: Bounds) -> anyhow::Result<CardId> {
    use std::cell::Cell;
    let made: Rc<Cell<Option<CardId>>> = Rc::default();
    let note = made.clone();
    shots.bench.update(|s, _, _| {
        s.then(
            Ask::Edit(Intent::Open {
                content,
                origin: Origin::Field,
            }),
            move |_, done, _, _| note.set(done.and_then(|d| d.card)),
        );
    })?;
    let asked = made.clone();
    shots.bench.settle(|_| true, |_| asked.get().is_some())?;
    let card = made.get().ok_or_else(|| anyhow::anyhow!("no card"))?;
    shots.bench.update(|s, _, _| {
        s.touch(card);
        s.enqueue(Ask::Place(vec![(card, at)]));
    })?;
    shots.bench.settle(
        |_| true,
        |s| {
            s.store
                .state
                .canvas
                .row(card)
                .is_some_and(|c| c.bounds == at)
        },
    )?;
    Ok(card)
}

/// A session card as the host makes it, without an agent behind it.
pub(super) fn session(shots: &mut Shots, title: &str, x: i32, y: i32) -> anyhow::Result<CardId> {
    session_on(shots, title, &[], x, y)
}

pub(super) fn session_on(
    shots: &mut Shots,
    title: &str,
    given: &[CardId],
    x: i32,
    y: i32,
) -> anyhow::Result<CardId> {
    use zephium_core::product::{CardKind, Owner};
    let product = shots.bench.product.clone();
    let product = product.ok_or_else(|| anyhow::anyhow!("no product"))?;
    let (scope, before) = shots.bench.read(|s| {
        (
            s.store.scope().0,
            s.run_cards().keys().copied().collect::<Vec<_>>(),
        )
    });
    let title = title.to_owned();
    tokio::runtime::Handle::current().block_on(async {
        let revision = product.snapshot(scope).await.map_err(told)?.revision;
        let start = zephium_host::product::CanvasEdit::Intent(Intent::StartRun {
            owner: Owner::Agent,
            title: title.clone(),
            cards: given.to_vec(),
        });
        let op = product.edit(scope, revision, start).await.map_err(told)?;
        let run = op.changes.iter().find_map(|c| match c {
            zephium_core::product::Change::Task(id) => Some(*id),
            _ => None,
        });
        let run = run.ok_or_else(|| anyhow::anyhow!("no run"))?;
        let open = zephium_host::product::CanvasEdit::Intent(Intent::Open {
            content: Open::Reference {
                title,
                kind: CardKind::AgentSession(run),
            },
            origin: Origin::Field,
        });
        product.edit(scope, op.revision, open).await.map_err(told)
    })?;
    let new = |s: &Shell| s.run_cards().keys().find(|c| !before.contains(c)).copied();
    shots.bench.settle(|_| true, |s| new(s).is_some())?;
    let card = shots
        .bench
        .read(new)
        .ok_or_else(|| anyhow::anyhow!("no card"))?;
    shots.bench.update(|s, _, _| {
        if let Some(mut bounds) = s.run_cards().get(&card).map(|c| c.bounds) {
            (bounds.x, bounds.y) = (x, y);
            s.enqueue(Ask::Place(vec![(card, bounds)]));
        }
    })?;
    shots.bench.settle(
        |_| true,
        |s| {
            s.run_cards()
                .get(&card)
                .is_some_and(|c| (c.bounds.x, c.bounds.y) == (x, y))
        },
    )?;
    Ok(card)
}

pub(super) fn told(e: impl std::fmt::Debug) -> anyhow::Error {
    anyhow::anyhow!("{e:?}")
}

pub(super) fn rect(x: i32, y: i32, width: u16, height: u16) -> Bounds {
    Bounds {
        x,
        y,
        width,
        height,
    }
}

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    shots
        .bench
        .update(|s, _, cx| s.set_travel(Duration::ZERO, cx))?;
    let old = shots.bench.read(Shell::workspace);
    shots.bench.update(|s, _, _| {
        s.then(
            Ask::Edit(Intent::CreateWorkspace("Opening site".into())),
            Shell::switched,
        )
    })?;
    shots.bench.settle(
        |_| true,
        |s| s.workspace() != old && s.waiting_edits.borrow().is_empty(),
    )?;
    let page = |url: &str, title: &str| Open::Page {
        url: url.into(),
        title: title.into(),
    };
    let served = put(
        shots,
        page("http://localhost:3000/booking", "Seats for the opening"),
        rect(672, 0, 600, 440),
    )?;
    let poster = put(
        shots,
        page("https://www.nasa.gov/moon", "The moon tonight"),
        rect(2064, 0, 420, 330),
    )?;
    shots.bench.update(|s, _, _| {
        s.new_note(
            "Opening night\n\nDoors at 19:00, seats kept for ten minutes.\nTwo seats each, no more.\nThe poster by Ada: red, black, paper."
                .into(),
        );
    })?;
    shots.bench.settle(|_| true, |s| s.cards().len() == 3)?;
    let note = shots.bench.read(|s| {
        let ids = s.cards().iter().map(|c| c.id);
        ids.rev().find(|id| *id != served && *id != poster)
    });
    if let Some(note) = note {
        shots
            .bench
            .update(|s, _, _| s.enqueue(Ask::Place(vec![(note, rect(2064, 380, 300, 220))])))?;
        shots.bench.settle(
            |_| true,
            |s| {
                s.card(note)
                    .is_some_and(|c| c.bounds == rect(2064, 380, 300, 220))
            },
        )?;
    }
    let dir = PathBuf::from(std::env::var("ZEPHIUM_PAGES").unwrap_or_default());
    shots.bench.update(|s, _, cx| {
        for (card, name) in [(served, "booking"), (poster, "moon")] {
            let bytes = std::fs::read(dir.join(format!("{name}.png"))).ok();
            if let Some(picture) = bytes.and_then(|b| media::decode(&b, 1280)) {
                let mut board = s.board.borrow_mut();
                board.media.set_picture(card, picture.into(), cx);
            }
        }
        s.working.installed = vec![
            agent::Provider::Claude,
            agent::Provider::Codex,
            agent::Provider::Acp {
                preset_or_custom: "gemini".into(),
            },
        ];
    })?;
    let a = session(shots, "Booking page for the opening", 0, 0)?;
    let b = session(shots, "Move the guest list to the new database", 0, 740)?;
    let c = session(shots, "Photos that load sideways", 704, 740)?;
    let d = session(shots, "The mail after a booking", 1360, 0)?;
    let e = session(shots, "Second look at the booking page", 1408, 740)?;
    let mut works = vec![booking(a), guests(b), photos(c), mail(d), review(e)];
    works[0].work.page = Some(served);
    works[0].work.serves = Some(3000);
    shots.bench.update(|s, _, cx| {
        let others = s.working.installed.clone();
        s.session_layer.update(cx, |l, cx| {
            l.hold_still(0.7);
            l.knows(others);
            for told in works {
                l.add(told.work, cx);
            }
        });
        s.place_sessions(cx);
        s.tell_sessions(cx);
        s.quiet(cx);
    })?;
    look(shots, Camera::new(Point::new(1240., 690.), 0.42))?;
    shots.take("a-five")?;
    // Without an engine behind them, pages show the picture they left.
    shots.bench.update(|s, _, _| {
        let mut board = s.board.borrow_mut();
        board.loading.extend([served, poster]);
        board.reveals.clear();
    })?;
    let pair = Camera::new(Point::new(636., 330.), 0.86);
    look(shots, pair)?;
    shots.take("b0-near")?;
    shots
        .bench
        .update(|s, w, cx| s.choose_session(Some(a), w, cx))?;
    shots.take("b1-near")?;
    for (card, at, name) in [
        (d, (1680., 330.), "d-asks"),
        (b, (320., 1070.), "d-done"),
        (c, (1024., 1070.), "d-changed"),
        (e, (1728., 1070.), "d-helpers"),
    ] {
        shots
            .bench
            .update(|s, w, cx| s.choose_session(Some(card), w, cx))?;
        look(shots, Camera::new(Point::new(at.0, at.1), 1.))?;
        shots.take(name)?;
    }
    shots
        .bench
        .update(|s, w, cx| s.choose_session(Some(a), w, cx))?;
    shots
        .bench
        .update(|s, w, cx| s.open_whole(a, Some(0), w, cx))?;
    shots.take("c-changes")?;
    shots.bench.update(|s, w, cx| {
        s.close_whole(w, cx);
        s.open_whole(a, None, w, cx);
    })?;
    shots.take("c-page")?;
    shots.bench.update(|s, w, cx| {
        s.close_whole(w, cx);
        s.set_field("/re".into(), w, cx);
    })?;
    look(shots, pair)?;
    shots.take("f-commands")?;
    shots.bench.update(|s, w, cx| {
        s.set_field("".into(), w, cx);
        s.session_intent(
            &crate::shell::sessions::SessionIntent::Anew(c, TurnId("1".into())),
            w,
            cx,
        );
    })?;
    look(shots, Camera::new(Point::new(1024., 1070.), 1.))?;
    shots.take("f-another-way")?;
    shots.bench.update(|s, w, cx| {
        s.close_whole(w, cx);
        s.choose_session(None, w, cx);
        s.begin_session(agent::Provider::Codex, w, cx);
        s.knows_folders("/Users/ada/code", &["opening-site", "guest-list"]);
        cx.notify();
    })?;
    shots.take("e-start")
}
