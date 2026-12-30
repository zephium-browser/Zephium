//! A made-up week from another launcher, brought into a profile that is thrown
//! away.
use super::*;
use zephium_host::exported::Own;

const MADE: &[u8] = include_bytes!("../../../../../zephium-import/src/launcher/made.export");
const PASSWORD: &str = "correct horse";

pub(super) fn apps() -> Arc<[App]> {
    let app = |name: &str, path: &str| App {
        id: format!("example.{}", name.to_lowercase()),
        name: name.into(),
        also: Vec::new(),
        path: format!("{path}/{name}.app"),
        used: None,
    };
    [
        app("Mail", "/System/Applications"),
        app("Music", "/Applications"),
        app("Notes", "/Applications"),
    ]
    .into()
}

impl Shell {
    fn stage_exported(&mut self, stage: Stage, all: bool, cx: &mut Context<Self>) {
        self.stage_start(super::super::StartStep::Bring, cx);
        self.everyday.start.as_mut().unwrap().exported = Some(Exported {
            stage,
            all,
            password: None,
        });
    }

    /// One of the steps for a picture.
    pub(in crate::shell) fn picture_exported(
        &mut self,
        step: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(format!("made.{}", exported::ENDS));
        std::fs::write(&path, MADE)?;
        let sealed = || exported::open(&path).map_err(|_| anyhow::anyhow!("it doesn’t open"));
        let all = step.ends_with("open");
        match step {
            "asks" => self.stage_exported(Stage::Asks, all, cx),
            "locked" | "wrong" => {
                let stage = Stage::Locked {
                    sealed: Arc::new(sealed()?),
                    wrong: step == "wrong",
                };
                self.stage_exported(stage, all, cx);
                self.ask_password(window, cx);
            }
            "failed" => {
                let why = said(exported::Wrong::Other);
                self.stage_exported(Stage::Failed(why), all, cx);
            }
            _ => {
                let export = sealed()?
                    .read(PASSWORD)
                    .map_err(|_| anyhow::anyhow!("it stays closed"))?;
                self.stage_exported(Stage::Reads, all, cx);
                self.review_exported(export, &apps(), cx);
                let there = self.exported().unwrap();
                there.all = all;
                if step == "done"
                    && let Stage::Review(comes) = &there.stage
                {
                    there.stage = Stage::Done {
                        came: comes.lines(),
                        stays: comes.stays.clone(),
                    };
                }
            }
        }
        cx.notify();
        Ok(())
    }
}

fn app(name: &str, own: Own) -> exported::App {
    exported::App {
        path: format!("/Applications/{name}.app"),
        own,
    }
}

fn planned(export: Export, may: &dyn Fn(&OwnKey) -> Result<(), Option<String>>) -> Comes {
    let mut habits = Habits::default();
    habits.give("n", "app:example.notes", "Notes");
    plan(
        export,
        Here {
            apps: &apps(),
            habits: &habits,
            searches: &ShortcutRegistry::default(),
            keeps: false,
            whose: None,
            keyboard: true,
            may,
        },
    )
}

#[test]
fn what_is_here_already_stays_and_the_rest_says_why() {
    let word = |word: &str| Own {
        word: Some(word.into()),
        ..Default::default()
    };
    let held = |lies, held| Own {
        keys: Some(Keys::At(lies, held)),
        ..Default::default()
    };
    let export = Export {
        apps: vec![
            app("Mail", word("n")),
            app("Notes", word("no")),
            app("Music", word("mu")),
            app("Chess", word("c")),
        ],
        words: vec![exported::Words {
            name: "Address".into(),
            text: "Harbour Street 12".into(),
            short: None,
            fills: false,
        }],
        ..Default::default()
    };
    let comes = planned(export, &|_| Ok(()));
    let given: Vec<_> = comes.given.iter().map(|one| one.word.as_str()).collect();
    assert_eq!(given, ["mu"]);
    assert_eq!(comes.stays.len(), 4, "{:?}", comes.stays);
    assert!(comes.pieces.is_empty());

    if cfg!(target_os = "macos") {
        let (alt, two) = ([false, false, true, false], [true, true, false, false]);
        let export = Export {
            apps: vec![
                app("Mail", held(46, two)),
                app("Music", held(46, two)),
                app("Notes", held(45, alt)),
            ],
            opens: Some(Keys::At(49, alt)),
            ..Default::default()
        };
        let comes = planned(export, &|own| match own.of.as_str() {
            own_keys::LAUNCHER => Err(None),
            "app:example.notes" => Err(Some("It has ⌥B here".into())),
            _ => Ok(()),
        });
        let keys: Vec<_> = comes.keys.iter().map(|own| own.of.as_str()).collect();
        assert_eq!(keys, ["app:example.mail"]);
        assert_eq!(comes.stays.len(), 3, "{:?}", comes.stays);
    }
}

#[test]
fn nothing_is_taken_before_it_was_seen_and_then_all_of_it() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(format!("made.{}", exported::ENDS));
    std::fs::write(&path, MADE)?;
    crate::shell::bench::run(|b| {
        let _keys =
            b.cx.update(|cx| launcher::pretend(cx, Vec::new(), |_, _| {}));
        b.update(|s, w, cx| {
            s.stage_exported(Stage::Asks, false, cx);
            s.open_exported(&path, w, cx);
        })?;
        fn stage(s: &Shell) -> &Exported {
            s.everyday
                .start
                .as_ref()
                .unwrap()
                .exported
                .as_ref()
                .unwrap()
        }
        let locked = |s: &Shell, was: bool| {
            matches!(&stage(s).stage, Stage::Locked { wrong, .. } if *wrong == was)
                && stage(s).password.is_some()
        };
        let habits = |s: &Shell| s.store.link.latest().memory.value.habits.clone();
        b.settle(|_| true, |s| locked(s, false))?;
        for (password, wrong) in [("another one", true), (PASSWORD, false)] {
            b.update(|s, w, cx| {
                let there = s.exported().unwrap();
                let input = there.password.as_ref().unwrap().0.clone();
                input.update(cx, |input, cx| input.set_value(password, w, cx));
                s.unlock_exported(w, cx);
                assert_eq!(input.read(cx).value(), "");
            })?;
            b.settle(
                |s| habits(s).given_to("m").is_none(),
                |s| match &stage(s).stage {
                    Stage::Locked { .. } => wrong && locked(s, true),
                    Stage::Review(_) => !wrong,
                    _ => false,
                },
            )?;
        }
        assert!(b.read(|s| stage(s).password.is_none()));
        b.update(|s, _, cx| s.take_exported(cx))?;
        b.settle(|_| true, |s| matches!(&stage(s).stage, Stage::Done { .. }))?;
        let (came, stays) = b.read(|s| match &stage(s).stage {
            Stage::Done { came, stays } => (came.clone(), stays.clone()),
            _ => unreachable!(),
        });
        println!("{came:#?}\n{stays:#?}");
        let mail = b.read(|s| habits(s).given_to("m").cloned()).unwrap();
        assert_eq!(mail.key, "app:example.mail");
        let hand = zephium_find::habits::Moment::now();
        let likely = b.read(|s| habits(s).likely(hand).join(" "));
        assert_eq!(likely, "app:example.mail app:example.music");
        let words = b.read(|s| s.word(Preference::Shortcuts, ""));
        let searches = ShortcutRegistry::from_setting(&words).unwrap();
        assert!(searches.entries().iter().any(|one| one.keywords == ["f"]));
        let brought = b.read(|s| s.store.link.latest().bookmarks.value.imported);
        assert_eq!(brought.map(|(n, _)| n), Some(1));
        if cfg!(target_os = "macos") {
            let keys = b.cx.update(|cx| launcher::all_keys(cx));
            let of: Vec<_> = keys.iter().map(|(own, _)| own.of.as_str()).collect();
            assert_eq!(
                of,
                [own_keys::LAUNCHER, own_keys::CLIPBOARD, "app:example.mail"]
            );
        }
        Ok(())
    })
}
