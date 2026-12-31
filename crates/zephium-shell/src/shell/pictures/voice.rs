//! Every state of a live conversation, with its real words.
use super::*;
use zephium_host::voice::live::Event;

use crate::shell::voice::live::tests::{acting, happen, moments, unanswered};

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    let ended = |name: &str| name.starts_with('1') && name > "11-z";
    for (name, events) in moments() {
        if name.starts_with("01") || ended(name) {
            let _events = unanswered(shots.bench)?;
        }
        shots.bench.update(|s, w, cx| happen(s, events, w, cx))?;
        shots.take(name)?;
        if name.starts_with("05") {
            shots.bench.update(|s, _, cx| acting(s, cx))?;
            shots.take("05-acting")?;
        }
    }
    Ok(())
}

/// The same in the chat: how it sounds in the field, what is heard under it.
pub(super) fn heard(shots: &mut Shots) -> anyhow::Result<()> {
    use super::chat::{ago, looks, said, say, FLIGHTS};
    use super::window::{fill, tell};
    use crate::shell::conversation::dialogue::Came;
    fill(shots)?;
    tell(shots, |s, w, cx| {
        looks(s, cx);
        s.toggle_talk(w, cx);
    })?;
    tell(shots, |s, _, cx| {
        let asked = "Which of these three is best for long flights?";
        say(s, ago(0, 1), asked, said(FLIGHTS), cx)
    })?;
    // As a sentence sounds: words, and a breath between them.
    let sounds = |own: bool| {
        (0..90).map(move |n: i32| {
            let word = (n % 11) as f32 / 11.;
            let breath = n % 31 > 24;
            let loud = (word * 3.1).sin() * (0.55 + 0.45 * ((n * 7) as f32).sin().abs());
            let loud = [if breath { 0. } else { loud }; 5];
            match own {
                true => Event::Listening(loud),
                false => Event::Sounding(loud),
            }
        })
    };
    let _events = unanswered(shots.bench)?;
    for (name, events) in moments() {
        let ended = name > "11-z";
        if ended && name != "12-limit" && name != "15-refused" {
            continue;
        }
        if ended {
            let _events = unanswered(shots.bench)?;
        }
        let own = events.iter().any(|e| matches!(e, Event::Listening(_)));
        let told = events.iter().any(|e| matches!(e, Event::Sounding(_)));
        shots.bench.update(|s, w, cx| {
            happen(s, events, w, cx);
            if own || told {
                happen(s, sounds(own).collect(), w, cx);
            }
        })?;
        shots.take(name)?;
    }
    shots.bench.update(|s, w, cx| {
        s.cancel_voice(cx);
        s.write_here("Is the Bose lighter than", w, cx);
    })?;
    let _events = unanswered(shots.bench)?;
    shots.bench.update(|s, w, cx| {
        happen(s, vec![Event::Waiting], w, cx);
        happen(s, sounds(true).collect(), w, cx);
    })?;
    shots.take("20-writes")?;
    // The voice is gone, and what was said stands in the talk.
    tell(shots, |s, w, cx| {
        s.cancel_voice(cx);
        s.write_here("", w, cx);
        for (ago, asked, told) in [
            (ago(0, 0), "And on a train?", "The Sony, by a little. Low noise is what it is best at, and it weighs almost nothing in your bag."),
            (ago(0, 0), "Do they fold?", "The Sony folds. The Bose only turns flat, so its case is wider."),
        ] {
            let came = Came {
                did: vec![],
                ..said(told)
            };
            say(s, ago, asked, came, cx);
        }
    })?;
    shots.take("21-kept")
}
