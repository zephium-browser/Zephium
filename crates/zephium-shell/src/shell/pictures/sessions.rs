//! Coding agents at work in one workspace, told through the types the real
//! ones are told in.

use super::*;
use crate::shell::sessions::Work;
use zephium_host::cards::outside::protocol::{
    self as agent, AttachmentKind, AttachmentRef, FileChangeKind, FileDiff, Item, ItemBody, ItemId,
    ItemStatus, OptionKind, Request, RequestId, RequestKind, RequestOption, SessionEvent, State,
    TurnId, TurnOutcome,
};

/// Tells one piece of work, one thing after the other.
struct Teller {
    work: Work,
    seq: u64,
    turn: u32,
}

impl Teller {
    fn new(n: u128, provider: agent::Provider, title: &str, model: &str) -> Self {
        let mut work = Work::new(CardId::from(n), &provider, title, "opening-site");
        work.model = model.to_owned().into();
        Self {
            work,
            seq: 0,
            turn: 0,
        }
    }

    fn turn(&self) -> TurnId {
        TurnId(self.turn.to_string())
    }

    fn state(&mut self, state: State) -> &mut Self {
        self.work.take(&SessionEvent::State(state));
        self
    }

    fn put(&mut self, status: ItemStatus, body: ItemBody) -> &mut Self {
        self.seq += 1;
        self.work.take(&SessionEvent::Item(Item {
            id: ItemId(self.seq.to_string()),
            turn: self.turn(),
            seq: self.seq,
            rev: 0,
            status,
            body,
        }));
        self
    }

    fn done(&mut self, body: ItemBody) -> &mut Self {
        self.put(ItemStatus::Done, body)
    }

    fn asks(&mut self, words: &str, given: &[(&str, AttachmentKind)]) -> &mut Self {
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

    fn says(&mut self, words: &str) -> &mut Self {
        self.done(ItemBody::Agent {
            markdown: words.into(),
        })
    }

    fn writes(&mut self, words: &str) -> &mut Self {
        self.put(
            ItemStatus::Running,
            ItemBody::Agent {
                markdown: words.into(),
            },
        )
    }

    fn reads(&mut self, files: &[&str]) -> &mut Self {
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

    fn runs(&mut self, status: ItemStatus, command: &str, out: &str, ms: u64) -> &mut Self {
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

    fn changes(&mut self, files: &[(&str, FileChangeKind, &str)]) -> &mut Self {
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

    fn ends(&mut self) -> &mut Self {
        let turn = self.turn();
        self.work.take(&SessionEvent::TurnEnded {
            turn,
            outcome: TurnOutcome::Completed,
        });
        self.state(State::Ready { awake: true })
    }

    fn wants(&mut self, kind: RequestKind, options: &[(&str, OptionKind)]) -> &mut Self {
        let turn = Some(self.turn());
        self.state(State::NeedsYou { turn });
        self.work.take(&SessionEvent::RequestOpened(Request {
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
        }));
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

const MORE: &str = "@@ -8,4 +8,9 @@\n   seats Seat[]\n-  mail String\n+  mail String\n+  until DateTime?\n+  @@index([until])\n }\n";

fn booking() -> Teller {
    let mut t = Teller::new(
        1,
        agent::Provider::Claude,
        "Booking page for the opening",
        "Opus 5.6",
    );
    t.work.effort = "High".into();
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

fn guests() -> Teller {
    let mut t = Teller::new(
        2,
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

fn photos() -> Teller {
    let mut t = Teller::new(
        3,
        agent::Provider::Acp {
            preset_or_custom: "gemini".into(),
        },
        "Photos that load sideways",
        "Gemini 3.5 Pro",
    );
    t.asks("Some photos from last year lie on their side. Find out why.", &[])
        .reads(&["/x/lib/photos.ts"])
        .runs(ItemStatus::Done, "pnpm test photos", "", 6_000)
        .changes(&[("lib/photos.ts", FileChangeKind::Update, MORE)])
        .says("Phones write down how they were held, and the resizer threw that away. It is read first now. All **38** photos of the opening stand upright, and there is a test with one of them.")
        .ends();
    t
}

fn mail() -> Teller {
    let mut t = Teller::new(
        4,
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
        },
        &[
            ("Send it", OptionKind::AllowOnce),
            ("Send any test mail", OptionKind::AllowSession),
            ("Don’t", OptionKind::Deny),
        ],
    );
    t
}

fn review() -> Teller {
    let mut t = Teller::new(
        5,
        agent::Provider::Codex,
        "Second look at the booking page",
        "GPT-6.3",
    );
    t.asks("Look over what Claude Code did on the booking page.", &[])
        .reads(&["/x/app/booking/page.tsx", "/x/lib/seats.ts"])
        .runs(ItemStatus::Running, "rg holdSeats app", "", 0);
    t
}

fn look(shots: &mut Shots, camera: Camera) -> anyhow::Result<()> {
    shots.bench.update(|s, _, cx| {
        s.canvas
            .update(cx, |c, cx| c.frame_view(camera, Duration::ZERO, cx));
    })
}

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    field::pages(shots)?;
    let places = [
        (booking(), 0., 0.),
        (guests(), 0., 620.),
        (photos(), 1500., 620.),
        (mail(), 1500., 0.),
        (review(), 0., 1240.),
    ];
    shots.bench.update(|s, _, cx| {
        s.session_layer.update(cx, |l, cx| {
            l.hold_still(0.7);
            for (told, x, y) in places {
                l.add(told.work, Point::new(x, y), cx);
            }
        });
        s.quiet(cx);
    })?;
    look(shots, Camera::new(Point::new(1150., 850.), 0.42))?;
    shots.take("a-five")?;
    look(shots, Camera::new(Point::new(520., 260.), 1.))?;
    shots.take("b1-near")?;
    let column = |on: bool| {
        move |s: &mut Shell, _: &mut Window, cx: &mut Context<Shell>| {
            s.session_layer.update(cx, |l, cx| {
                l.column = on;
                cx.notify();
            });
        }
    };
    shots.bench.update(column(true))?;
    shots.take("b2-column")?;
    shots.bench.update(column(false))?;
    look(shots, Camera::new(Point::new(2020., 260.), 1.))?;
    shots.take("d-asks")?;
    shots.bench.update(|s, _, cx| {
        s.session_layer
            .update(cx, |l, cx| l.open(Some(CardId::from(1)), cx));
    })?;
    shots.take("c-whole")?;
    Ok(())
}
