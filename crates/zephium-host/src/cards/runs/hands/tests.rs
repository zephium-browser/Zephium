use super::*;
use crate::{cards::Profile, contract::Window, ProfileDirectory};
use w::hands::{Do, Receipt, Step};
use zephium_core::product::{Intent, Open, Origin};
use zephium_product::CanvasEdit;

/// A window that shows nothing: it opens and closes what it is told to, and
/// has one page in front.
pub(crate) struct Pretended {
    pub front: Option<(CardId, WorkspaceId, String, String)>,
    pub settings: Vec<(&'static str, &'static str, String)>,
    pub shown: Vec<String>,
}

pub(crate) fn sits(hands: &Arc<Hands>, scope: Scope, pretended: Arc<Mutex<Pretended>>) {
    let mut orders = hands.desk.sits(1, scope);
    let hands = hands.clone();
    tokio::spawn(async move {
        while let Some(order) = orders.recv().await {
            match order {
                Order::Front(reply) => {
                    let _ = reply.send(pretended.lock().unwrap().front.clone());
                }
                Order::Show(things, reply) => {
                    let mut opened = vec![];
                    for thing in &things {
                        if let Some(Is::Page(url) | Is::Bookmark(_, url)) = &thing.is {
                            let card = open(&hands.product, scope, url, &thing.title).await;
                            opened.push((scope.workspace.unwrap(), card));
                        }
                    }
                    let names = things.iter().map(|t| match t.title.is_empty() {
                        true => format!("{:?}", t.is),
                        false => t.title.clone(),
                    });
                    pretended.lock().unwrap().shown.extend(names);
                    let _ = reply.send(Ok(opened));
                }
                Order::Close(cards, reply) => {
                    let now = hands.product.snapshot(scope).await.unwrap().revision;
                    let done = hands
                        .product
                        .edit(scope, now, CanvasEdit::Remove(cards))
                        .await;
                    let _ = reply.send(done.map(drop).map_err(|e| format!("{e:?}")));
                }
                Order::Settings(reply) => {
                    let pretended = pretended.lock().unwrap();
                    let rows = pretended.settings.iter().map(|(id, name, is)| {
                        thing(Is::Setting((*id).into()), (*name).into(), is.clone())
                    });
                    let _ = reply.send(rows.collect());
                }
                Order::Set(id, value, reply) => {
                    let mut pretended = pretended.lock().unwrap();
                    let row = pretended.settings.iter_mut().find(|row| row.0 == id);
                    let _ = reply.send(match row {
                        Some(row) => {
                            let was = std::mem::replace(&mut row.2, value.clone());
                            let row = thing(Is::Setting(id), row.1.into(), value);
                            Ok((row, Some(was)))
                        }
                        None => Err("There is no such setting".into()),
                    });
                }
                Order::Stands(..) => {}
                Order::Focus(minutes, _, reply) => {
                    let _ = reply.send(Ok(format!("{} minutes", minutes.unwrap_or(25))));
                }
            }
        }
    });
}

pub(crate) async fn open(product: &Product, scope: Scope, url: &str, title: &str) -> CardId {
    let ids = || async {
        let now = product.snapshot(scope).await.unwrap();
        let cards = now.canvas.map(|c| c.cards).unwrap_or_default();
        (now.revision, cards.iter().map(|c| c.id).collect::<Vec<_>>())
    };
    let (revision, before) = ids().await;
    let page = Intent::Open {
        content: Open::Page {
            url: url.into(),
            title: title.into(),
        },
        origin: Origin::Field,
    };
    let page = CanvasEdit::Intent(page);
    product.edit(scope, revision, page).await.unwrap();
    let (_, after) = ids().await;
    after.into_iter().find(|id| !before.contains(id)).unwrap()
}

fn step(does: Do, with: &[Is], text: &str) -> Step {
    Step {
        with: with.to_vec(),
        names: with.iter().map(|_| String::new()).collect(),
        text: text.into(),
        ..Step::new(does)
    }
}

fn titles(shown: &[Shown]) -> Vec<String> {
    let rows = shown.iter().flat_map(|s| &s.rows);
    rows.map(|t| t.title.clone()).collect()
}

/// Everything it does in the app is really done, in any workspace, and all
/// of it can be taken back.
#[tokio::test]
async fn what_it_does_is_done_and_can_be_taken_back() {
    // One that is kept: a private one has no history.
    let (dir, temp) = ProfileDirectory::throwaway().unwrap();
    drop(dir);
    let dir = ProfileDirectory::open(temp.path().to_owned()).unwrap();
    let profile = Profile::prepare(dir).await.unwrap();
    let (mut link, writer) = Window::connect(&profile).await.unwrap();
    let here = link.advance().canvas.scope;
    let hands = profile.runs.hands.get().unwrap().clone();
    let pretended = Arc::new(Mutex::new(Pretended {
        front: None,
        settings: vec![
            ("look.dark", "Dark mode", "off".into()),
            (
                "look.size",
                "Page size",
                "110% | 90%, 100%, 110%, 125%".into(),
            ),
        ],
        shown: vec![],
    }));
    sits(&hands, here, pretended.clone());
    let key = Key {
        profile: here.profile,
        space: here.space,
        workspace: here.workspace.unwrap(),
        run: ResourceId::generate(),
    };
    let ferry = open(
        &hands.product,
        here,
        "https://ferry.example/",
        "Ferry times",
    )
    .await;
    let hotel = open(
        &hands.product,
        here,
        "https://hotel.example/",
        "Hotel Alfama",
    )
    .await;
    let card = |id| Is::Card(key.workspace, id);

    let see = |shelf, find: &'static str| {
        let hands = hands.clone();
        async move {
            let find = Some(find.to_owned()).filter(|f| !f.is_empty());
            let look = Look {
                at: vec![shelf],
                find: find.into_iter().collect(),
                days: None,
                read: vec![],
            };
            titles(&hands.look(key, look).await.unwrap())
        }
    };
    let act = |step: Step| {
        let hands = hands.clone();
        async move {
            let did = hands.act(key, vec![step]).await.unwrap();
            let receipt: Receipt = did.into_iter().next().unwrap();
            assert!(receipt.done, "{}", receipt.says);
            receipt
        }
    };
    let back = || async { hands.take_back(key, None).await.unwrap() };

    // Pages: into a workspace of their own, and closed there from here.
    let moved = Step {
        named: Some("Lisbon".into()),
        ..step(Do::Move, &[card(ferry), card(hotel)], "")
    };
    let moved = act(moved).await;
    assert!(see(Shelf::Workspaces, "")
        .await
        .contains(&"Lisbon".to_owned()));
    let Some(Is::Workspace(lisbon)) = moved.things[0].is else {
        panic!("no workspace");
    };
    let away = Is::Card(lisbon, ferry);
    let closed = act(step(Do::Close, std::slice::from_ref(&away), "")).await;
    assert!(closed.gone && closed.back);
    assert_eq!(see(Shelf::Pages, "").await, ["Hotel Alfama"]);
    back().await;
    assert_eq!(see(Shelf::Pages, "").await.len(), 2);
    back().await;
    assert!(!see(Shelf::Workspaces, "")
        .await
        .contains(&"Lisbon".to_owned()));
    let snapshot = hands.product.snapshot(here).await.unwrap();
    assert_eq!(snapshot.canvas.unwrap().cards.len(), 2);

    // Closed where they are looking, the window does it.
    act(step(Do::Close, &[card(ferry)], "")).await;
    assert_eq!(see(Shelf::Pages, "").await, ["Hotel Alfama"]);
    back().await;

    // Of two that went only the one they meant comes back, and the other
    // still can.
    act(step(Do::Close, &[card(ferry), card(hotel)], "")).await;
    let again = act(step(Do::Undo, &[card(hotel)], "")).await;
    assert_eq!((again.says.as_str(), again.back), ("Back again", false));
    assert_eq!(see(Shelf::Pages, "").await, ["Hotel Alfama"]);
    let twice = hands
        .clone()
        .act(key, vec![step(Do::Undo, &[card(hotel)], "")]);
    assert!(!twice.await.unwrap()[0].done);
    back().await;
    assert_eq!(see(Shelf::Pages, "").await.len(), 2);

    // A task, on another day, done, and gone.
    let mut plan = step(Do::Task, &[], "Call the ferry office");
    plan.day = Some("2031-05-06".into());
    plan.time = Some("9:30".into());
    let task = act(plan).await.things[0].is.clone().unwrap();
    assert_eq!(see(Shelf::Tasks, "ferry").await, ["Call the ferry office"]);
    let mut later = step(Do::Task, std::slice::from_ref(&task), "");
    later.day = Some("2031-05-07".into());
    act(later).await;
    let Is::Task(id) = task else {
        panic!("no task")
    };
    let now = hands.task(key, id).await.unwrap();
    assert_eq!(now.due.unwrap().to_string(), "2031-05-07");
    assert_eq!(now.due_time.as_deref(), Some("09:30"));
    act(step(Do::Finish, std::slice::from_ref(&task), "")).await;
    assert!(hands.task(key, id).await.unwrap().state.closed());
    back().await;
    back().await;
    let now = hands.task(key, id).await.unwrap();
    assert_eq!(now.due.unwrap().to_string(), "2031-05-06");
    assert!(!now.state.closed());

    // A note, a line under its list, and back to what it said.
    let note = act(step(Do::Note, &[], "# Maya\n\n- the red scarf")).await;
    let note = note.things[0].is.clone().unwrap();
    act(step(
        Do::Note,
        std::slice::from_ref(&note),
        "- tickets by Friday",
    ))
    .await;
    let Is::Note(id) = note else {
        panic!("no note")
    };
    let said = hands.note(key, id).await.unwrap().0;
    assert!(
        said.ends_with("- the red scarf\n- tickets by Friday\n"),
        "{said}"
    );
    assert_eq!(see(Shelf::Notes, "promised").await.len(), 0);
    assert_eq!(see(Shelf::Notes, "scarf").await, ["Maya"]);
    back().await;
    // A picture in a note takes none of the room its words need.
    let photo = format!(
        "# Trip\n\n![Picture](data:image/jpeg;base64,{})\nferry at nine",
        "A".repeat(WHOLE)
    );
    let trip = act(step(Do::Note, &[], &photo)).await;
    let trip = trip.things[0].is.clone().unwrap();
    let read = hands.whole(key, &trip).await.unwrap().rows.remove(0).text;
    assert!(
        read.contains("(a picture)\nferry at nine"),
        "{}",
        read.len()
    );
    let said = hands.note(key, id).await.unwrap().0;
    assert!(said.trim_end().ends_with("- the red scarf"), "{said}");

    // One that is to stand beside a page lies on the canvas too, and one
    // that is to be here does.
    use zephium_core::product::CardKind;
    let lies = async |id: ResourceId| {
        let now = hands.product.snapshot(here).await.unwrap();
        let cards = now.canvas.unwrap().cards;
        let mut cards = cards.iter();
        let card = cards.find(|card| card.kind == CardKind::Note(id))?;
        Some(card.origin)
    };
    let front = pretended.lock().unwrap().front.replace((
        ferry,
        key.workspace,
        "https://ferry.example/".into(),
        "Ferry times".into(),
    ));
    for (to, named, says, origin) in [
        (
            Some(card(hotel)),
            None,
            "Note, beside hotel.example",
            Origin::Card(hotel),
        ),
        // It led on to another page of the site.
        (
            Some(Is::Page("https://www.hotel.example/rooms".into())),
            None,
            "Note, beside hotel.example",
            Origin::Card(hotel),
        ),
        (
            Some(Is::Front),
            None,
            "Note, beside ferry.example",
            Origin::Card(ferry),
        ),
        (
            None,
            Some("Ferry"),
            "Note, beside ferry.example",
            Origin::Card(ferry),
        ),
        (None, None, "Note, on the canvas", Origin::Field),
        (
            None,
            Some("the canvas"),
            "Note, on the canvas",
            Origin::Field,
        ),
    ] {
        let done = act(Step {
            to,
            named: named.map(Into::into),
            stands: true,
            ..step(Do::Note, &[], "# Price\n\n89 euro")
        })
        .await;
        assert_eq!(done.says, says);
        let Some(Is::Note(id)) = done.things[0].is else {
            panic!("no note")
        };
        assert_eq!(lies(id).await, Some(origin));
        assert_eq!(see(Shelf::Notes, "euro").await, ["Price"]);
        back().await;
        assert_eq!(lies(id).await, None);
        assert!(see(Shelf::Notes, "euro").await.is_empty());
    }
    pretended.lock().unwrap().front = front;
    let kept = act(step(Do::Note, &[], "# Ana lands at nine")).await;
    let Some(Is::Note(id)) = kept.things[0].is else {
        panic!("no note")
    };
    assert_eq!((kept.says.as_str(), lies(id).await), ("Note", None));
    // It can come there later, and goes from there alone.
    let stands = Step {
        to: Some(card(hotel)),
        stands: true,
        ..step(Do::Note, &[Is::Note(id)], "")
    };
    act(stands).await;
    assert_eq!(lies(id).await, Some(Origin::Card(hotel)));
    // Deleted, it leaves nothing behind, and it comes back whole.
    let gone = act(step(Do::Delete, &[Is::Note(id)], "")).await;
    assert!(gone.gone && gone.back);
    assert_eq!(lies(id).await, None);
    assert!(see(Shelf::Notes, "Ana").await.is_empty());
    back().await;
    assert_eq!(lies(id).await, Some(Origin::Card(hotel)));
    back().await;
    assert_eq!(lies(id).await, None);
    assert_eq!(see(Shelf::Notes, "Ana").await, ["Ana lands at nine"]);
    back().await;

    // A bookmark in a folder that was not there.
    let keep = Step {
        named: Some("Trips".into()),
        ..step(Do::Bookmark, &[card(hotel)], "")
    };
    act(keep).await;
    assert_eq!(see(Shelf::Bookmarks, "alfama").await, ["Hotel Alfama"]);
    assert_eq!(see(Shelf::Bookmarks, "").await, ["Trips"]);
    back().await;
    assert!(see(Shelf::Bookmarks, "").await.is_empty());

    // A page of what they looked at, forgotten and brought back.
    use zephium_core::ports::store::Store as _;
    let necklace = "https://shop.example/necklace";
    (hands.store).record_visit(key.profile, necklace.into(), "Silver necklace".into());
    let forget = step(Do::ForgetHistory, &[Is::Page(necklace.into())], "");
    act(forget).await;
    assert!(see(Shelf::History, "").await.is_empty());
    back().await;
    assert_eq!(see(Shelf::History, "").await, ["Silver necklace"]);

    // Several at once, of which one is not open: into a new workspace, which
    // the next step finds by its name.
    let named = |does, with: &[Is]| Step {
        named: Some("The move".into()),
        ..step(does, with, "")
    };
    let steps = vec![
        step(Do::Workspace, &[], "The move"),
        named(Do::Open, &[Is::Page("https://ikea.example/".into())]),
        named(Do::Move, &[card(hotel)]),
    ];
    let did = hands.clone().act(key, steps).await.unwrap();
    assert!(did.iter().all(|r| r.done), "{did:?}");
    let rooms = see(Shelf::Workspaces, "").await;
    assert_eq!(rooms.iter().filter(|name| *name == "The move").count(), 1);
    let snapshot = hands.product.snapshot(here).await.unwrap();
    assert_eq!(snapshot.canvas.unwrap().cards.len(), 1);
    back().await;
    let snapshot = hands.product.snapshot(here).await.unwrap();
    assert_eq!(snapshot.canvas.unwrap().cards.len(), 2);

    // A setting, and what it was.
    act(step(Do::Set, &[Is::Setting("look.dark".into())], "on")).await;
    assert_eq!(pretended.lock().unwrap().settings[0].2, "on");
    back().await;
    assert_eq!(pretended.lock().unwrap().settings[0].2, "off");
    // "Bigger" is the next step, and there is none after the last.
    let size = || pretended.lock().unwrap().settings[1].2.clone();
    let bigger = |way: &str| step(Do::Set, &[Is::Setting("look.size".into())], way);
    act(bigger("more")).await;
    assert_eq!(size(), "125%");
    back().await;
    act(bigger("less")).await;
    assert_eq!(size(), "100%");
    pretended.lock().unwrap().settings[1].2 = "125% | 100%, 125%".into();
    let did = hands.clone().act(key, vec![bigger("more")]);
    let did = did.await.unwrap();
    assert!(!did[0].done);
    assert_eq!(did[0].says, "It is at its most already: 125%");

    // What is not there is not said to be done, and the rest goes on.
    let gone = step(Do::Finish, &[Is::Task(ResourceId::generate())], "");
    let did = hands
        .clone()
        .act(key, vec![gone, step(Do::Workspace, &[], "Taxes")]);
    let did = did.await.unwrap();
    assert!(!did[0].done && did[1].done, "{did:?}");
    back().await;
    // Nothing is left of any of it but what was there before.
    assert!(!see(Shelf::Workspaces, "")
        .await
        .contains(&"Taxes".to_owned()));

    drop(hands);
    drop(link);
    assert!(writer.finish().await);
    assert!(profile.close().await);
}
