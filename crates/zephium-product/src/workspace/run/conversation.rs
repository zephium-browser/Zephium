use super::*;
use zephium_agentic::PageDataBoundary;
use zephium_core::work::model::*;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Conversation {
    pub messages: Vec<WorkModelMessage>,
    pub pending: Vec<Reply>,
    pub first: usize,
    /// Where those begin that came in for the turn that is written now.
    #[serde(default)]
    pub fresh: usize,
    pub since: usize,
    corrections: usize,
    pub cards: Vec<CardId>,
    pub skills: Vec<String>,
    /// Those of them that are theirs and have to be opened to be read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub closed: Vec<String>,
    #[serde(default)]
    pub unnamed: bool,
    #[serde(default)]
    pub conclude: bool,
    /// The stronger model has taken over.
    #[serde(default)]
    pub stronger: bool,
    /// It was told once that what it had read carries no answer.
    #[serde(default)]
    pub thin: bool,
    /// It was sent once for what its table still lacks.
    #[serde(default)]
    pub filling: bool,
    /// It was told once what they asked for and it does not have.
    #[serde(default)]
    pub whole: bool,
    /// It was told once to answer before it offers a way there.
    #[serde(default)]
    pub early: bool,
    /// They replied to what the finished answer asked, and it is gone through
    /// again with that. Until it is written whole, it stands as it was.
    #[serde(default)]
    pub renews: bool,
    /// The answer as it was written.
    #[serde(default)]
    pub page: String,
    pub memories: Vec<ResourceId>,
    /// What else went on in this workspace when they asked.
    #[serde(default)]
    pub others: Vec<ResourceId>,
    /// What it looked at of theirs, by its short names.
    #[serde(default)]
    pub known: hands::Known,
}

impl Conversation {
    pub fn knowing(known: hands::Known) -> Self {
        Self {
            known,
            ..Self::default()
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Reply {
    pub id: String,
    pub card: Option<CardId>,
    pub more: Vec<String>,
    pub site: Option<String>,
    pub body: Value,
    pub error: bool,
    pub action: bool,
    /// It asked for something in the browser itself, when so much was done.
    #[serde(default)]
    pub did: Option<usize>,
    /// Asked to open pages as the person.
    #[serde(default)]
    pub visit: bool,
}

impl Reply {
    pub fn refuse(&mut self, reason: &str) {
        self.error = true;
        self.body = json!(truncate(reason, 300).0);
    }
}

impl Conversation {
    // Drop old page bodies before evicting complete assistant/result pairs.
    pub fn bound(&mut self, limit: usize) -> Result<()> {
        let mut bytes = encoded(&self.messages)?.len();
        if bytes <= limit {
            return Ok(());
        }
        for m in &mut self.messages {
            if let WorkModelMessage::ToolResults(results) = m {
                for r in results {
                    if r.content.len() > 2048 && r.content.contains("\"evidence\"") {
                        let before = r.content.len();
                        let (Some((start, rest)), Some((_, end))) = (
                            r.content.split_once('\n'),
                            r.content.trim_end().rsplit_once('\n'),
                        ) else {
                            continue;
                        };
                        let Some((json, _)) = rest.trim_end().rsplit_once('\n') else {
                            continue;
                        };
                        if let Ok(mut body) = serde_json::from_str::<Value>(json)
                            && let Some(pages) = body["pages"].as_array_mut()
                        {
                            for page in pages {
                                if let Some(text) = page["evidence"].as_str() {
                                    page["evidence"] = json!(truncate(text, 384).0);
                                }
                            }
                            r.content = format!("{start}\n{body}\n{end}\n");
                            bytes = bytes.saturating_sub(before.saturating_sub(r.content.len()));
                            if bytes <= limit {
                                return Ok(());
                            }
                        }
                    }
                }
            }
        }
        while self.messages.len() > 3 && encoded(&self.messages)?.len() > limit {
            let count = if matches!(self.messages.get(2), Some(WorkModelMessage::ToolResults(_))) {
                2
            } else {
                1
            };
            self.messages.drain(1..=count);
        }
        Ok(())
    }
}

pub(super) fn evidence(i: usize, s: &Source) -> Value {
    let mut value = json!({"source":i+1,"evidence":s.text,"card":s.card});
    if let Some((url, title)) = &s.page {
        value["publisher_domain"] = json!(url::Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned)));
        value["title"] = json!(title);
    }
    if let Some(date) = &s.dated {
        value["dated"] = json!(date);
    }
    if s.pictured() {
        value["picture"] = json!(true);
    }
    if matches!(s.kind, CardKind::Answer(_)) {
        value["earlier_answer"] = json!(true);
    }
    value
}

const ENOUGH: &str = "If this answers them, write the answer now, as short as your two examples. Look on only for what would change it, all of that at once.";

impl<H: Host + Checkpoints + 'static> Run<H> {
    pub(super) async fn conversation(&mut self, canvas: &Canvas) -> Result<()> {
        use WorkModelMessage::*;
        use WorkModelPart::Text;
        let boundary = PageDataBoundary::for_run(self.key().run.bytes());
        if self.state.chat.messages.is_empty() {
            let mut outline = self.outline(canvas).await?;
            let talks = self.state.request.aside || self.state.request.beside;
            let others = talks.then(|| self.host.at_work(self.key()));
            let others = others.into_iter().flatten().take(8);
            let (others, asked): (Vec<_>, Vec<_>) = others.unzip();
            let chat = &mut self.state.chat;
            if let Some(cards) = outline["cards"].as_array_mut() {
                for item in cards {
                    if let Ok(id) = serde_json::from_value::<CardId>(item["card"].clone()) {
                        chat.cards.push(id);
                        item["card"] = json!(format!("card{}", chat.cards.len()));
                    }
                }
            }
            chat.others = others;
            chat.unnamed = outline["unnamed"] == true;
            chat.skills = outline["skills"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s["name"].as_str().map(str::to_owned))
                .collect();
            if self.state.request.builds() {
                let all = outline["skills"].as_array().into_iter().flatten();
                let closed = all.filter(|s| s["guide"].is_null());
                let names = closed.filter_map(|s| s["name"].as_str());
                chat.closed = names.map(str::to_owned).collect();
            }
            chat.memories = outline["knowledge"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| serde_json::from_value(s["id"].clone()).ok())
                .collect();
            let now = jiff::Zoned::now();
            let mut context = json!({"workspace":outline,"today":now.date().to_string(),"time_zone":now.time_zone().iana_name(),
                "offset":now.offset().to_string(),"languages":sys_locale::get_locales().filter(|s|safe(s,40)).take(5).collect::<Vec<_>>()});
            if let Some(home) = zephium_search::Home::get() {
                context["lives_in"] = json!(home.country);
                context["pays_in"] = json!(home.currency);
            }
            let mut parts = vec![Text(boundary.evidence(context.to_string()))];
            if !asked.is_empty() {
                let asked = asked.iter().enumerate();
                let asked: Vec<_> = asked
                    .map(|(n, words)| json!({"work":n+1,"asked":truncate(words, 240).0}))
                    .collect();
                let at_work = json!({ "at_work": asked });
                parts.push(Text(boundary.evidence(at_work.to_string())));
            }
            if !self.state.request.before.is_empty() {
                let before = json!({"earlier_steps":self.state.request.before});
                parts.push(Text(boundary.evidence(before.to_string())));
            }
            // What was said last stands last, right before what they say now, and
            // what was said before that ahead of all that was read. A short
            // question is taken up with whatever talk is nearest to it.
            let sources = self.state.sources.iter().enumerate();
            let (said, read): (Vec<_>, Vec<_>) =
                sources.partition(|(_, s)| self.state.earlier.cards.contains(&s.card));
            let mut last = vec![];
            for (i, s) in said {
                let mut entry = evidence(i, s);
                let at = match s.text.rfind(&format!("\n{ASKED}")) {
                    Some(at) => Some(at + 1),
                    None => s.text.starts_with(ASKED).then_some(0),
                };
                if let Some(at) = at
                    && let Some((question, answer)) = s.text[at + ASKED.len()..].split_once('\n')
                {
                    if at > 0 {
                        entry["evidence"] = json!(s.text[..at].trim_end());
                        parts.push(Text(boundary.evidence(entry.to_string())));
                    }
                    if let Some(entry) = entry.as_object_mut() {
                        entry.remove("evidence");
                    }
                    entry["last_question"] = json!(question);
                    entry["last_answer"] = json!(answer.trim_end());
                }
                last.push(Text(boundary.evidence(entry.to_string())));
            }
            for (i, s) in read {
                if s.page.is_some() || !matches!(s.kind, CardKind::Search(_)) {
                    let mut entry = evidence(i, s);
                    if self.state.request.beside {
                        let given = &self.state.request.selected;
                        match given.iter().position(|c| c.card == s.card) {
                            Some(0) => {
                                entry["current_page"] = json!(true);
                                if given[0].quote.as_ref().is_some_and(|q| {
                                    q.split_whitespace().eq(s.text.split_whitespace())
                                }) {
                                    entry["marked"] = json!(true);
                                }
                                if let Some((url, _)) = &s.page
                                    && !self.state.sources[..i].iter().any(|p| p.card == s.card)
                                {
                                    entry["address"] = json!(url);
                                }
                            }
                            Some(index) if !matches!(s.kind, CardKind::Answer(_)) => {
                                entry["reference"] = json!(format!("@{index}"))
                            }
                            _ => {}
                        }
                    }
                    parts.push(Text(boundary.evidence(entry.to_string())));
                }
            }
            // The page's own words and selector, so read as the page is.
            if let Some(picked) = &self.state.request.picked {
                let picked = json!({ "picked_piece": picked });
                parts.push(Text(boundary.evidence(picked.to_string())));
            }
            // Without its address a page of before can be spoken of and not opened.
            let seen = self.state.earlier.seen.iter();
            let seen = seen.filter(|(title, _)| !title.is_empty()).take(SEEN);
            let seen: Vec<_> = seen
                .map(|(title, url)| json!({"title":title,"address":url}))
                .collect();
            if self.host.has_hands() && self.state.request.typed && !seen.is_empty() {
                let seen = json!({ "seen_before": seen });
                parts.push(Text(boundary.evidence(seen.to_string())));
            }
            if !self.actions.is_empty() {
                let offers = self.actions.iter().enumerate().map(|(index,a)|json!({"index":index,"source":a.source,"effect":a.action.effect,"preview":a.action.preview})).collect::<Vec<_>>();
                parts.push(Text(
                    boundary.evidence(json!({"actions":offers}).to_string()),
                ));
            }
            // Pre-conversation checkpoints may already contain a completed action.
            for a in &self.state.record {
                if matches!(
                    a,
                    Activity::Used(..) | Activity::Declined | Activity::Workflow(_)
                ) {
                    parts.push(Text(boundary.evidence(json!({"receipt":a}).to_string())));
                }
            }
            // An earlier turn supplied as a card is evidence only, never a new
            // instruction.
            parts.extend(last);
            let question = Text(self.state.request.words.clone());
            if self.state.earlier.sources == 0 {
                parts.insert(0, question);
            } else {
                parts.push(question);
            }
            chat.messages.push(User(parts));
        }
        self.append_results()
    }

    pub(super) fn append_results(&mut self) -> Result<()> {
        use WorkModelMessage::*;
        use WorkModelPart::Text;
        let boundary = PageDataBoundary::for_run(self.key().run.bytes());
        let mut results = vec![];
        let first = self.state.chat.first;
        for mut r in std::mem::take(&mut self.state.chat.pending) {
            if let Some(at) = r.did.filter(|_| !r.error) {
                let did = self.state.did.get(at..).unwrap_or_default();
                let known = &mut self.state.chat.known;
                r.body = did.iter().map(|receipt| known.told(receipt)).collect();
                if did.is_empty() {
                    r.refuse("They said no, so nothing of it was done. Do not ask again.");
                }
            }
            if r.action && !r.error {
                let receipts: Vec<_> = self
                    .state
                    .record
                    .iter()
                    .skip(self.state.chat.since)
                    .filter(|a| {
                        matches!(
                            a,
                            Activity::Used(..)
                                | Activity::Declined
                                | Activity::Refused
                                | Activity::Workflow(_)
                        )
                    })
                    .collect();
                if receipts.is_empty() {
                    r.refuse("No receipt. Do not retry the action.");
                } else {
                    r.body = json!({"receipts":receipts});
                }
            }
            let visited: Vec<_> = self
                .state
                .record
                .iter()
                .skip(self.state.chat.since)
                .filter_map(|a| match a {
                    Activity::Visited(id) if r.visit => Some(*id),
                    _ => None,
                })
                .collect();
            if r.visit && !r.error && visited.is_empty() {
                r.refuse(
                    "The person did not want this opened. Do not ask again; answer without it.",
                );
            }
            if !r.error && (r.card.is_some() || !r.more.is_empty() || r.action || r.visit) {
                let mut pages = vec![];
                let mut unread = vec![];
                let mut actions = vec![];
                let mut hits = vec![];
                if let Some(card) = r.card
                    && let Some(list) = self.state.sources.iter().skip(first).find(|s| {
                        s.card == card && s.page.is_none() && matches!(s.kind, CardKind::Search(_))
                    })
                {
                    hits = evidence::hits(&list.text);
                    unread = hits
                        .iter()
                        .filter(|h| !self.state.seen(&h.url))
                        .take(6)
                        .map(|h| json!({"title":h.title,"url":h.url.as_str()}))
                        .collect();
                }
                for (i, s) in self.state.sources.iter().enumerate().skip(first) {
                    if (s.page.is_none() && matches!(s.kind, CardKind::Search(_)))
                        || matches!(s.kind, CardKind::Image(_))
                    {
                        continue;
                    }
                    if Some(s.card) != r.card
                        && !visited.contains(&s.card)
                        && !r.action
                        && !s.page.as_ref().is_some_and(|(url, _)| {
                            r.more.contains(url)
                                || matches!(s.kind, CardKind::Page(_))
                                    && hits.iter().any(|h| h.url.as_str() == url)
                        })
                    {
                        continue;
                    }
                    let mut page = evidence(i, s);
                    if let Some(site) = &r.site
                        && let Some(domain) = page["publisher_domain"].as_str()
                        && !domain.eq_ignore_ascii_case(site)
                        && !domain.ends_with(&format!(".{site}"))
                    {
                        page["outside_requested_site"] = json!(site);
                    }
                    pages.push(page);
                    for (n, a) in self
                        .actions
                        .iter()
                        .enumerate()
                        .filter(|(_, a)| usize::from(a.source) == i + 1)
                    {
                        actions.push(json!({"index":n,"source":i+1,"effect":a.action.effect,"preview":a.action.preview}));
                    }
                }
                if !r.action {
                    r.body = json!({});
                }
                if !pages.is_empty() {
                    r.body["pages"] = json!(pages);
                } else if !r.action {
                    r.body["missing"] =
                        json!("No readable page returned. Do not repeat this call.");
                }
                if !unread.is_empty() {
                    r.body["unread"] = json!(unread);
                }
                if !actions.is_empty() {
                    r.body["actions"] = json!(actions);
                }
            }
            results.push(WorkModelToolResult {
                call: r.id,
                content: boundary.evidence(r.body.to_string()),
                is_error: r.error,
            });
        }
        let read = self
            .state
            .sources
            .iter()
            .skip(first)
            .any(|s| s.page.is_some());
        let enough = match self.builds() {
            true => self.enough().unwrap_or_else(|| self.what_now()),
            false => self.enough().unwrap_or_else(|| ENOUGH.into()),
        };
        let chat = &mut self.state.chat;
        chat.fresh = first;
        if !results.is_empty() {
            chat.messages.push(ToolResults(results));
            // Pages are long. What an answer looks like is far behind them.
            if read && !self.state.request.beside {
                chat.messages.push(User(vec![Text(enough)]));
            }
        }
        for words in self.state.corrections.iter().skip(chat.corrections) {
            chat.messages
                .push(User(vec![Text(words.clone()), Text(TOLD.into())]));
        }
        chat.corrections = self.state.corrections.len();
        chat.bound(150 * 1024)
    }

    /// Takes in what they changed about a finished answer.
    pub(super) fn take_reply(&mut self, words: String) -> Result<()> {
        use WorkModelPart::Text;
        // What they changed in it themselves was never told.
        let now = match self.answer().goes_back() {
            true => Some(self.state.lines(AS_IT_STANDS.into())?),
            false => None,
        };
        let boundary = PageDataBoundary::for_run(self.key().run.bytes());
        let mut parts = vec![Text(words.clone())];
        parts.extend(now.map(|now| Text(boundary.evidence(now))));
        parts.push(Text(REPLIED.into()));
        self.take_in(words);
        self.append_results()?;
        let chat = &mut self.state.chat;
        // It came as one message with what it is for.
        if matches!(chat.messages.last(), Some(WorkModelMessage::User(_))) {
            chat.messages.pop();
        }
        chat.messages.push(WorkModelMessage::User(parts));
        (chat.renews, chat.conclude) = (true, false);
        (chat.thin, chat.filling, chat.early) = (false, false, false);
        chat.whole = false;
        self.state.answer.turns();
        Ok(())
    }
}

const AS_IT_STANDS: &str =
    "The answer as it stands now, with what they changed in it themselves:\n";
/// So many pages and results of before are called by their address.
const SEEN: usize = 20;
const TOLD: &str = "They say this while you work on what they asked. What they asked first stays asked: the answer is still to that, with this in it. Leave out only what they take back.";
const REPLIED: &str = "They read your answer and say this to it. It holds from now on, in place of what you went by or asked at its end. Look up what it changes and what you do not have yet, and keep what still holds, with its pages. Then write the whole answer again as if you had known it from the start. It takes the place of the one that stands there, so not a word about a change.";

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compaction_shortens_the_old_page_inside_its_boundary() {
        use WorkModelMessage::*;
        let boundary = PageDataBoundary::for_run([7; 16]);
        let text = json!({"pages":[{"source":1,"evidence":"a".repeat(4096)}]});
        let mut chat = Conversation::default();
        chat.messages
            .push(User(vec![WorkModelPart::Text("Compare".into())]));
        chat.messages.push(Assistant(vec![WorkModelPart::ToolCall(
            WorkModelToolCall {
                id: "a".into(),
                name: "web_search".into(),
                arguments: json!({"query":"watches"}),
            },
        )]));
        chat.messages.push(ToolResults(vec![WorkModelToolResult {
            call: "a".into(),
            content: boundary.evidence(text.to_string()),
            is_error: false,
        }]));
        chat.messages.push(Assistant(vec![WorkModelPart::Text(
            "What was learned.".into(),
        )]));
        chat.bound(2048).unwrap();
        let ToolResults(results) = &chat.messages[2] else {
            panic!()
        };
        assert_eq!(
            results[0].content,
            boundary
                .evidence(json!({"pages":[{"source":1,"evidence":"a".repeat(384)}]}).to_string())
        );
        assert!(
            matches!(&chat.messages[3],Assistant(v) if matches!(&v[0],WorkModelPart::Text(t) if t=="What was learned."))
        );
    }
}
