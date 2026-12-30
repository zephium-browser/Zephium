//! What is known of a thing beside the pages found for it. Whoever knows
//! something tells it in these parts: the engine's own panel, the catalogue
//! that comes with the app, and whatever else is asked one day. A sheet takes
//! what it lacks, and never lets go of what it has.

use super::{same, Clip, Jump, Page, Sheet, Shot};
use url::Url;

/// One figure worth seeing before anything is read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Figure {
    pub value: String,
    /// What it counts, or who gives it.
    pub note: String,
    /// The site it is from.
    pub of: Option<Url>,
    /// The words that find what it is told of.
    pub ask: Option<String>,
}

/// Every part may be missing. One that is not sure is left out.
#[derive(Clone, Default)]
pub struct Known {
    /// Where it is at home.
    pub home: Option<Url>,
    /// One line on what it is.
    pub about: Option<String>,
    /// A few lines more.
    pub words: Option<String>,
    pub figures: Vec<Figure>,
    pub facts: Vec<(String, String)>,
    /// Parts of its own place, and where else it speaks.
    pub jumps: Vec<Jump>,
    pub shots: Vec<Shot>,
    pub clips: Vec<Clip>,
    /// What people say of it.
    pub voices: Vec<Page>,
}

/// More figures than this are a table.
const FIGURES: usize = 4;
pub(super) const FACTS: usize = 4;

impl Sheet {
    /// A few of them are read. The rest is kept for a closer look.
    pub(super) fn keep_facts(&mut self) {
        let more = self.facts.split_off(self.facts.len().min(FACTS));
        self.more_facts.splice(0..0, more);
    }

    /// Takes what is not there yet.
    pub fn know(&mut self, known: Known) {
        let empty = self.about.as_ref().is_none_or(String::is_empty);
        if empty && known.about.is_some() {
            self.about = known.about;
        }
        if self.home.is_none()
            && !self.official
            && self.shots.is_empty()
            && let Some(home) = &known.home
            && let Some(host) = home.host_str()
        {
            // The pages found do not lead there.
            self.jumps.push(Jump {
                id: "home".to_owned(),
                name: host.trim_start_matches("www.").to_owned(),
                note: None,
                url: home.clone(),
                at: None,
            });
        }
        self.home = self.home.take().or(known.home);
        // A sentence without its beginning belongs to something else.
        let begins = |words: &String| !words.starts_with(char::is_lowercase);
        let words = known.words.filter(begins);
        self.words = self.words.take().or(words);
        for figure in known.figures {
            if !self.figures.iter().any(|f| f.note == figure.note) {
                self.figures.push(figure);
            }
        }
        self.figures.truncate(FIGURES);
        for (name, value) in known.facts {
            let mut there = self.facts.iter().chain(&self.more_facts);
            if !there.any(|(n, _)| *n == name) {
                self.facts.push((name, value));
            }
        }
        self.keep_facts();
        for jump in known.jumps {
            let there = |j: &Jump| j.name == jump.name || j.url == jump.url;
            if !self.jumps.iter().any(there) {
                self.jumps.push(jump);
            }
        }
        // Parts of its own place stand before what is said elsewhere.
        let is_outside = |jump: &Jump| jump.at.is_some() || super::names::is_posts(&jump.name);
        self.jumps.sort_by_key(is_outside);
        let name = &self.name;
        self.jumps.retain(|jump| !same(&jump.name, name));
        if self.shots.is_empty() {
            self.shots = known.shots;
        }
        for clip in known.clips {
            self.add_clip(clip);
        }
        for voice in known.voices {
            if !self.voices.iter().any(|v| v.url == voice.url) {
                self.voices.push(voice);
            }
        }
    }
}

#[test]
fn what_is_there_stays_and_only_gaps_are_filled() {
    let url = |s: &str| Url::parse(s).unwrap();
    let figure = |value: &str| Figure {
        value: value.into(),
        note: "Rating".into(),
        ..Figure::default()
    };
    let jump = |name: &str, at: Option<Url>| Jump {
        id: name.into(),
        name: name.into(),
        note: None,
        url: url(&format!("https://{name}.example/")),
        at,
    };
    let mut sheet = Sheet {
        about: Some("2010 film".into()),
        figures: vec![figure("8/10")],
        jumps: vec![jump("talk", Some(url("https://talk.example/")))],
        official: true,
        ..Sheet::default()
    };
    sheet.know(Known {
        about: Some("A dream".into()),
        words: Some("It goes on.".into()),
        figures: vec![figure("3/10")],
        facts: (0..9).map(|n| (n.to_string(), String::new())).collect(),
        jumps: vec![jump("talk", None), jump("prices", None)],
        ..Known::default()
    });
    assert_eq!(sheet.about.as_deref(), Some("2010 film"));
    assert_eq!(sheet.words.as_deref(), Some("It goes on."));
    assert_eq!(sheet.figures, [figure("8/10")]);
    assert_eq!((sheet.facts.len(), sheet.more_facts.len()), (FACTS, 5));
    // Parts of the place itself stand before the ways out of it.
    let names: Vec<_> = sheet.jumps.iter().map(|j| &*j.name).collect();
    assert_eq!(names, ["prices", "talk"]);
}
