//! Runs and their answers for the shots, replayed from recordings: the answer
//! as it was written, with its formulas worked out again, and the pages it
//! was read from.
//!
//! `SHOTS_RUNS` names a folder with `asked.txt`, `plan.txt`, `searches.txt`,
//! `sources.json` and `answer.json`, and `page-N.png` for pages that were
//! open. With `SHOTS_READ` set, the pages are looked at as the app does it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::SharedString;
use serde_json::Value;
use zephium_canvas_model::Point;
use zephium_host::cards::runs::{Block, Cell, Fate, Op, Output, Part};
use zephium_shell::answer::{self, AnswerView, Findings, Hit, QuestionCard, Source};
use zephium_shell::media;
use zephium_shell::model::CardId;

/// A page that was read, as the recording has it.
pub struct Page {
    pub url: String,
    pub title: String,
    pub open: bool,
    pub picture: Option<PathBuf>,
    search: usize,
    words: SharedString,
}

pub struct Run {
    pub asked: String,
    pub plan: Vec<SharedString>,
    searches: Vec<Search>,
    sources: Vec<Option<Page>>,
    blocks: Vec<Block>,
    written: HashMap<u16, i64>,
    icons: PathBuf,
    picture: Option<Vec<u8>>,
}

type Formula = Vec<Op>;

struct Search {
    words: String,
    found: usize,
    hits: Vec<(String, String)>,
}

fn words(dir: &Path, name: &str) -> anyhow::Result<Vec<String>> {
    let text = std::fs::read_to_string(dir.join(name))?;
    let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    Ok(lines.map(str::to_owned).collect())
}

/// "Title https://site/page | what it says" on every line.
fn hits(text: &str) -> Vec<(String, String)> {
    text.split(" | ")
        .flat_map(|s| s.split('\n'))
        .filter_map(|line| {
            let at = line.find("https://")?;
            let url = line[at..].split_whitespace().next()?;
            let title = line[..at].trim();
            (!title.is_empty()).then(|| (title.to_owned(), url.to_owned()))
        })
        .collect()
}

impl Run {
    pub fn read(dir: &Path) -> anyhow::Result<Self> {
        let mut answer: Value = serde_json::from_slice(&std::fs::read(dir.join("answer.json"))?)?;
        let list: Vec<Value> = serde_json::from_slice(&std::fs::read(dir.join("sources.json"))?)?;
        let names = words(dir, "searches.txt").unwrap_or_default();
        let mut cards: Vec<String> = Vec::new();
        let mut searches: Vec<Search> = Vec::new();
        for source in &list {
            let kind = source["kind"].as_object().and_then(|k| k.keys().next());
            if kind.is_none_or(|k| k != "Search") || !source["page"].is_null() {
                continue;
            }
            let card = source["card"].as_str().unwrap_or_default().to_owned();
            let hits = hits(source["text"].as_str().unwrap_or_default());
            let words = names.get(cards.len()).cloned();
            searches.push(Search {
                words: words.unwrap_or_else(|| "What was looked for".into()),
                found: hits.len(),
                hits,
            });
            cards.push(card);
        }
        let sources = list
            .iter()
            .enumerate()
            .map(|(i, source)| {
                let page = source["page"].as_array()?;
                let url = page.first()?.as_str()?.to_owned();
                let kind = source["kind"].as_object()?.keys().next()?;
                let card = source["card"].as_str().unwrap_or_default();
                let picture = dir.join(format!("page-{}.png", i + 1));
                let found = |s: &Search| s.hits.iter().any(|h| h.1 == url);
                Some(Page {
                    open: kind == "Page",
                    title: page.get(1)?.as_str()?.to_owned(),
                    picture: picture.exists().then_some(picture),
                    words: answer::begins(
                        source["text"].as_str().unwrap_or_default(),
                        page.get(1)?.as_str()?,
                    ),
                    search: cards
                        .iter()
                        .position(|c| c == card)
                        .or_else(|| searches.iter().position(found))
                        .unwrap_or(0),
                    url,
                })
            })
            .collect();
        Ok(Self {
            asked: words(dir, "asked.txt")?.join(" "),
            plan: words(dir, "plan.txt")?
                .into_iter()
                .map(Into::into)
                .collect(),
            searches,
            sources,
            blocks: serde_json::from_value(answer["blocks"].take())?,
            written: serde_json::from_value(answer["written_for"].take())?,
            icons: dir.join("../icons"),
            picture: std::fs::read(dir.join("picture.png")).ok(),
        })
    }

    /// The pages that were open on the canvas, at most `most`.
    pub fn opened(&self, most: usize) -> Vec<&Page> {
        let pages = self.sources.iter().flatten();
        pages.filter(|p| p.open).take(most).collect()
    }

    /// Where the run has its cards, from where its question stands.
    pub fn page_place(from: Point, i: usize) -> (i32, i32) {
        (from.x as i32 + 1040, from.y as i32 + i as i32 * 400)
    }
    pub fn answer_place(from: Point) -> Point {
        Point::new(from.x + 1640., from.y)
    }

    /// What was asked and what came out of it, when `read` pages were read.
    pub fn question(
        &self,
        from: Point,
        read: usize,
        cards: &HashMap<String, CardId>,
        done: bool,
    ) -> QuestionCard {
        let pages: Vec<&Page> = self.sources.iter().flatten().collect();
        let fate = |url: &str| match pages.iter().position(|p| p.url == url) {
            Some(at) if at < read => Fate::Read,
            Some(at) if at < read + 3 && !done => Fate::Reading,
            _ => Fate::Found,
        };
        let searches = self.searches.iter().enumerate().map(|(i, search)| {
            let own = pages.iter().filter(|p| p.search == i);
            let mut all: Vec<(String, String)> =
                own.map(|p| (p.title.clone(), p.url.clone())).collect();
            for hit in &search.hits {
                if all.iter().all(|h| h.1 != hit.1) {
                    all.push(hit.clone());
                }
            }
            all.sort_by_key(|h| match fate(&h.1) {
                Fate::Read => 0,
                Fate::Reading => 1,
                _ => 2,
            });
            let read = all.iter().filter(|h| fate(&h.1) == Fate::Read).count();
            let hits: Vec<Hit> = all
                .iter()
                .take(answer::FINDINGS_HITS)
                .map(|(title, url)| Hit {
                    url: url.clone(),
                    key: url.clone(),
                    title: title.clone().into(),
                    site: media::site_name(url).unwrap_or_default().into(),
                    icon: self.icon(url),
                    picture: None,
                    words: pages
                        .iter()
                        .find(|p| p.url == *url)
                        .map(|p| p.words.clone())
                        .unwrap_or_default(),
                    fate: fate(url),
                })
                .collect();
            Findings {
                card: CardId::from(i as u128 + 900),
                at: from + Point::new(480., i as f32 * answer::FINDINGS_H),
                query: search.words.clone().into(),
                working: hits.iter().any(|h| h.fate == Fate::Reading),
                found: search.found.max(all.len()),
                read,
                hits,
            }
        });
        QuestionCard {
            searches: searches.collect(),
            pages: cards
                .iter()
                .map(|(url, id)| (*id, Some(url.clone())))
                .collect(),
            at: from,
            words: self.asked.clone().into(),
            plan: self.plan.clone(),
            kept: match read {
                0 => "Nothing read yet.".into(),
                n => format!("Read {n} pages; nothing written yet.").into(),
            },
            done,
        }
    }

    /// The first `parts` of the answer, with its controls set to `set`.
    pub fn view(
        &self,
        parts: usize,
        set: &HashMap<u16, i64>,
        cards: &HashMap<String, CardId>,
    ) -> AnswerView {
        let picture = self.picture();
        let controls: HashMap<u16, i64> = self
            .blocks
            .iter()
            .filter_map(|b| match &b.part {
                Part::Control { value, .. } => {
                    Some((b.id, set.get(&b.id).copied().unwrap_or(*value)))
                }
                _ => None,
            })
            .collect();
        let work = |f: &Formula| eval(f, &controls).unwrap_or_default();
        let blocks = self
            .blocks
            .iter()
            .take(parts)
            .filter_map(|b| {
                let out = match &b.part {
                    Part::Control { .. } => Output::Control(*controls.get(&b.id)?),
                    Part::Text { cases, values, .. } => Output::Lead {
                        case: cases
                            .iter()
                            .position(|c| work(&c.when) != 0)
                            .map_or(0, |i| i + 1),
                        values: values.iter().map(|v| work(&v.value)).collect(),
                    },
                    Part::Figures { items } => Output::Figures(
                        items
                            .iter()
                            .map(|i| i.amount.as_ref().map(|a| work(&a.value)))
                            .collect(),
                    ),
                    Part::Table { rows, pick, .. } => Output::Table(
                        rows.iter()
                            .map(|row| {
                                row.iter()
                                    .map(|cell| match cell {
                                        Cell::Label(s) => s.clone(),
                                        Cell::Observed(f) => f.text.clone(),
                                        Cell::Calculated(f) => work(f).to_string(),
                                    })
                                    .collect()
                            })
                            .collect(),
                        pick.as_ref().and_then(|p| usize::try_from(work(p)).ok()),
                    ),
                    Part::Chart { points, .. } => {
                        Output::Chart(points.iter().map(|p| work(&p.value)).collect())
                    }
                    _ => Output::Static,
                };
                let mut block = answer::shown(b, &out)?;
                if let answer::Part::Image { picture: at, .. } = &mut block.part {
                    at.clone_from(&picture);
                }
                Some(block)
            })
            .collect();
        let sources = self
            .sources
            .iter()
            .map(|page| match page {
                Some(page) => Source {
                    card: cards.get(&page.url).copied().or(Some(1.into())),
                    site: media::site_name(&page.url).unwrap_or_default().into(),
                    icon: self.icon(&page.url),
                    title: page.title.clone().into(),
                    url: Some(page.url.clone().into()),
                    live: cards.contains_key(&page.url),
                    picture: None,
                    words: page.words.clone(),
                },
                None => Source {
                    card: None,
                    site: "Search results".into(),
                    icon: None,
                    title: "Read the search results".into(),
                    url: None,
                    live: false,
                    picture: None,
                    words: "".into(),
                },
            })
            .collect();
        AnswerView {
            card: 2.into(),
            asked: self.asked.clone().into(),
            blocks,
            sources,
            next: None,
        }
    }

    pub fn icon_file(&self, url: &str) -> Option<PathBuf> {
        let file = self.icons.join(format!("{}.png", media::site(url)?));
        file.exists().then_some(file)
    }
    /// The picture the answer shows.
    fn picture(&self) -> Option<Arc<gpui::RenderImage>> {
        Some(Arc::new(media::decode(self.picture.as_ref()?, 1200)?))
    }

    /// The site's own mark, as it was kept beside the recordings.
    pub fn icon(&self, url: &str) -> Option<Arc<gpui::RenderImage>> {
        let image = media::decode(&std::fs::read(self.icon_file(url)?).ok()?, 64)?;
        Some(Arc::new(image))
    }

    pub fn written(&self) -> HashMap<u16, i64> {
        self.written.clone()
    }
    /// A control and a value it can be moved to.
    pub fn lower(&self) -> Option<(u16, i64)> {
        self.blocks.iter().find_map(|b| match &b.part {
            Part::Control { value, .. } => Some((b.id, value * 2 / 5 / 10 * 10)),
            _ => None,
        })
    }
}

/// The number in words such as "$1,249.50" or "7.25 euros".
fn number(text: &str) -> Option<f64> {
    let from = text.find(|c: char| c.is_ascii_digit())?;
    let tail = &text[from..];
    let to = tail
        .find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',')
        .unwrap_or(tail.len());
    let digits: String = tail[..to].chars().filter(|c| *c != ',').collect();
    digits.trim_end_matches('.').parse().ok()
}

fn eval(formula: &Formula, controls: &HashMap<u16, i64>) -> Option<i64> {
    let mut stack: Vec<f64> = Vec::new();
    for op in formula {
        let two = |stack: &mut Vec<f64>| Some((stack.pop()?, stack.pop()?));
        let n = match op {
            Op::Constant(n) | Op::Value { number: n, .. } => *n as f64,
            Op::Millionths(n) => *n as f64 / 1e6,
            Op::Control(id) => *controls.get(id)? as f64,
            Op::Money { text, .. } => number(text)?,
            Op::Unit(_) => continue,
            Op::Field(_) => return None,
            Op::Add => two(&mut stack).map(|(b, a)| a + b)?,
            Op::Sub => two(&mut stack).map(|(b, a)| a - b)?,
            Op::Mul => two(&mut stack).map(|(b, a)| a * b)?,
            Op::Div => two(&mut stack).map(|(b, a)| a / b)?,
            Op::Le => two(&mut stack).map(|(b, a)| f64::from(a <= b))?,
            Op::Eq => two(&mut stack).map(|(b, a)| f64::from(a == b))?,
            Op::If => {
                let (no, yes) = two(&mut stack)?;
                if stack.pop()? != 0. {
                    yes
                } else {
                    no
                }
            }
        };
        stack.push(n);
    }
    stack.pop().map(|n| n.round() as i64)
}
