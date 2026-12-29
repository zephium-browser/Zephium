use super::*;
use zephium_agentic::PageDataBoundary;
use zephium_core::work::model::*;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Conversation {
    pub messages: Vec<WorkModelMessage>,
    pub pending: Vec<Reply>,
    pub first: usize,
    pub since: usize,
    corrections: usize,
    pub cards: Vec<CardId>,
    pub skills: Vec<String>,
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
    /// It was sent once for what its table still lacks. What it wrote stands
    /// until it has written it again.
    #[serde(default)]
    pub filling: bool,
    /// The one it told them it leans to, before it wrote.
    #[serde(default)]
    pub leans: Option<String>,
    /// The one they saw it take first.
    #[serde(default)]
    pub took: Option<String>,
    /// What decides for what they want, set out before it looked.
    #[serde(default)]
    pub aim: Option<Aim>,
    /// What it asked them, as it stands under an answer made without that.
    #[serde(default)]
    pub standing: String,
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
}

/// What they want it for, and what has to be true of it for that, the
/// weightiest first.
#[derive(Clone, Serialize, Deserialize)]
pub(in crate::workspace) struct Aim {
    pub wanted: String,
    pub decides: Vec<String>,
}

impl Aim {
    /// As it is reminded of it.
    pub fn said(&self) -> String {
        let decides = self.decides.join("; ");
        let wanted = self.wanted.trim_end_matches('.');
        format!(" They want this: {wanted}. For that, as you set out yourself, these decide, the weightiest first: {decides}.")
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

const ENOUGH: &str = "If this leaves their question open, look on, and if it already leans one way, say so beside those calls (lean). If they will buy or book, and what you would weigh against each other is not here on pages that offer it today where they live, look all of it up now, at once. If it settles it, write the answer now in its three parts, no longer than the two examples, and what there is to choose from in one table. Only a plan, a text or an explanation they asked for runs on.";

impl<H: Host + Checkpoints + 'static> Run<H> {
    pub(super) async fn conversation(&mut self, canvas: &Canvas) -> Result<()> {
        use WorkModelMessage::*;
        use WorkModelPart::Text;
        let boundary = PageDataBoundary::for_run(self.key().run.bytes());
        if self.state.chat.messages.is_empty() {
            let mut outline = self.outline(canvas).await?;
            let chat = &mut self.state.chat;
            if let Some(cards) = outline["cards"].as_array_mut() {
                for item in cards {
                    if let Ok(id) = serde_json::from_value::<CardId>(item["card"].clone()) {
                        chat.cards.push(id);
                        item["card"] = json!(format!("card{}", chat.cards.len()));
                    }
                }
            }
            chat.unnamed = outline["unnamed"] == true;
            chat.skills = outline["skills"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s["name"].as_str().map(str::to_owned))
                .collect();
            chat.memories = outline["knowledge"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| serde_json::from_value(s["id"].clone()).ok())
                .collect();
            let now = jiff::Zoned::now();
            let context = json!({"workspace":outline,"today":now.date().to_string(),"time_zone":now.time_zone().iana_name(),
                "offset":now.offset().to_string(),"languages":sys_locale::get_locales().filter(|s|safe(s,40)).take(5).collect::<Vec<_>>()});
            let mut parts = vec![Text(boundary.evidence(context.to_string()))];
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
        let chat = &mut self.state.chat;
        if !results.is_empty() {
            chat.messages.push(ToolResults(results));
            // Pages are long. What an answer looks like is far behind them.
            if read && !self.state.request.beside {
                let aims = chat.aim.as_ref().map(|aim| {
                    let said = aim.said();
                    format!("{} While no page has told you the first of these for each of them, look for that. It opens your reason and your table. ", said.trim_start())
                });
                let words = aims.unwrap_or_default() + ENOUGH;
                chat.messages.push(User(vec![Text(words)]));
            }
        }
        for words in self.state.corrections.iter().skip(chat.corrections) {
            chat.messages.push(User(vec![Text(words.clone())]));
        }
        chat.corrections = self.state.corrections.len();
        chat.bound(150 * 1024)
    }

    /// Takes in the reply to what the answer asked at its end.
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
        (chat.renews, chat.filling, chat.conclude) = (true, true, false);
        (chat.took, chat.leans) = (None, None);
        self.state.answer.turns();
        Ok(())
    }
}

const AS_IT_STANDS: &str =
    "The answer as it stands now, with what they changed in it themselves:\n";
const REPLIED: &str = "That is their reply to what you asked at the end. Go through the answer with it: look up what it changes and what you do not have yet, and keep what still holds, with its pages. Then write the whole answer again as if you had known it from the start, in the same form if that still fits. It takes the place of the one that stands there, so say nothing of a change, and do not ask the same again.";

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
