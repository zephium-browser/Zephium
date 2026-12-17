use super::*;
use crate::tasks::{AgentProviderKind, TaskRefusal, Timestamp};
struct Word<'a> {
    text: &'a str,
    start: u16,
    end: u16,
    consumed: bool,
    attach_punctuation: bool,
}
impl Word<'_> {
    fn span(&self, kind: SpanKind) -> CaptureSpan {
        CaptureSpan {
            start_utf16: self.start,
            end_utf16: self.end,
            kind,
        }
    }
}
fn words(line: &str) -> Vec<Word<'_>> {
    let mut words = vec![];
    let mut start = None;
    let mut offset = 0u16;
    let mut quoted = false;
    for (i, c) in line
        .char_indices()
        .chain(std::iter::once((line.len(), ' ')))
    {
        if (c.is_whitespace() && !quoted) || i == line.len() {
            if let Some((at, start)) = start.take() {
                words.push(Word {
                    text: &line[at..i],
                    start,
                    end: offset,
                    consumed: false,
                    attach_punctuation: false,
                })
            }
        } else {
            start.get_or_insert((i, offset));
            if c == '"' {
                quoted = !quoted;
            }
        }
        offset += c.len_utf16() as u16;
    }
    words
}
impl CaptureCatalog {
    fn matches(&self, prefix: &str, areas: bool, area: Option<SpaceId>) -> Vec<&HomeCandidate> {
        let key = name_key(prefix.trim_matches('"'));
        if key.chars().count() < 2 {
            return vec![];
        }
        let mut hits = vec![];
        let mut exact = false;
        for (name, home) in &self.homes {
            if areas != matches!(home, HomeCandidate::Area { .. })
                || area.is_some_and(|a| home.area() != a)
                || !name.starts_with(&key)
            {
                continue;
            }
            if name == &key {
                if !exact {
                    hits.clear();
                    exact = true
                }
                hits.push(home)
            } else if !exact {
                hits.push(home)
            }
        }
        hits
    }
    fn home(&self, word: &str) -> Vec<&HomeCandidate> {
        if !word.matches('"').count().is_multiple_of(2) {
            return vec![];
        }
        if let Some((a, p)) = word.split_once('/') {
            let areas = self.matches(a, true, None);
            return areas
                .into_iter()
                .flat_map(|a| self.matches(p, false, Some(a.area())))
                .collect();
        }
        let areas = self.matches(word, true, None);
        if areas.is_empty() {
            self.matches(word, false, None)
        } else {
            areas
        }
    }
}
enum OwnerToken {
    Person,
    Default,
    Agent(TaskAgent),
}
fn owner(word: &str, catalog: &CaptureCatalog) -> Option<OwnerToken> {
    let (provider, acp_agent) = match word.to_ascii_lowercase().as_str() {
        "me" | "you" => return Some(OwnerToken::Person),
        "agent" => return Some(OwnerToken::Default),
        "codex" => (AgentProviderKind::Codex, None),
        "claude" => (AgentProviderKind::Claude, None),
        "gemini" => (AgentProviderKind::Acp, Some("gemini".into())),
        _ => {
            let id = catalog.acp.iter().find(|s| s.eq_ignore_ascii_case(word))?;
            (AgentProviderKind::Acp, Some(id.clone()))
        }
    };
    Some(OwnerToken::Agent(TaskAgent {
        provider,
        acp_agent,
        model: None,
        folder: None,
    }))
}
pub fn parse(
    input: &str,
    today: Date,
    _now: Timestamp,
    context: &CaptureContext,
    catalog: &CaptureCatalog,
) -> Result<CaptureReading, TaskRefusal> {
    if !valid_input(input) || !context.validate() {
        return Err(TaskRefusal::Invalid);
    }
    let (line, notes) = input.split_once('\n').unwrap_or((input, ""));
    let mut reading = CaptureReading {
        title: String::new(),
        notes: notes.trim().to_string(),
        area: context.area,
        project: context.project,
        owner: TaskOwner::You,
        agent: None,
        priority: TaskPriority::None,
        date: None,
        time: None,
        repeat: None,
        spans: vec![],
        ambiguities: vec![],
    };
    if let Some(s) = context.selection.as_deref().filter(|s| !s.is_empty()) {
        if !reading.notes.is_empty() {
            reading.notes.push_str("\n\n")
        }
        for (i, line) in s.lines().enumerate() {
            if i > 0 {
                reading.notes.push('\n')
            }
            reading.notes.push_str("> ");
            reading.notes.push_str(line)
        }
    }
    let mut tokens = words(line);
    let mut person = false;
    let mut agent = None;
    let mut candidate_bytes = 0;
    for w in &mut tokens {
        if !w.text.starts_with(['#', '@', '!']) {
            continue;
        }
        let mut quoted = false;
        let end = w
            .text
            .char_indices()
            .find_map(|(i, c)| {
                if c == '"' {
                    quoted = !quoted
                }
                (!quoted && matches!(c, ',' | '.' | ';' | ':')).then_some(i)
            })
            .unwrap_or(w.text.len());
        let text = &w.text[..end];
        let mut span = w.span(SpanKind::Area);
        span.end_utf16 = w.start + text.encode_utf16().count() as u16;
        if let Some(name) = text.strip_prefix('#') {
            match catalog.home(name).as_slice() {
                [home] => {
                    reading.area = Some(home.area());
                    reading.project = match home {
                        HomeCandidate::Project { id, .. } => {
                            span.kind = SpanKind::Project;
                            Some(*id)
                        }
                        _ => None,
                    };
                }
                [] => continue,
                hits => {
                    candidate_bytes += hits
                        .iter()
                        .map(|h| h.label().len() + std::mem::size_of::<HomeCandidate>())
                        .sum::<usize>();
                    if candidate_bytes > 65536 {
                        return Err(TaskRefusal::Capacity);
                    }

                    reading.ambiguities.push(Ambiguity {
                        span,
                        candidates: hits.iter().map(|h| (**h).clone()).collect(),
                    });
                    continue;
                }
            }
        } else if let Some(name) = text.strip_prefix('@') {
            match owner(name, catalog) {
                Some(OwnerToken::Person) => person = true,
                Some(other) => agent = Some(other),
                None => continue,
            }
            span.kind = SpanKind::Owner
        } else if let Some(name) = text.strip_prefix('!') {
            reading.priority = match name.to_ascii_lowercase().as_str() {
                "1" | "urgent" => TaskPriority::Urgent,
                "2" | "high" => TaskPriority::High,
                "3" | "medium" | "med" => TaskPriority::Medium,
                "4" | "low" => TaskPriority::Low,
                _ => continue,
            };
            span.kind = SpanKind::Priority
        } else {
            continue;
        }
        reading.spans.push(span);
        w.text = &w.text[text.len()..];
        w.start = span.end_utf16;
        w.attach_punctuation = true;
        w.consumed = w.text.is_empty();
    }
    if let Some(agent) = agent {
        reading.owner = if person {
            TaskOwner::Both
        } else {
            TaskOwner::Agent
        };
        let selected = match agent {
            OwnerToken::Agent(a) => Some(a),
            _ => reading.area.and_then(|a| catalog.defaults.get(&a)).cloned(),
        };
        reading.agent = Some(selected.map_or(CaptureAgent::NeedsAgent, CaptureAgent::Selected))
    }
    let remaining: Vec<_> = tokens
        .iter()
        .enumerate()
        .filter(|(_, w)| !w.consumed)
        .map(|(i, w)| (i, w.text.to_ascii_lowercase()))
        .collect();
    let lower: Vec<_> = remaining.iter().map(|(_, s)| s.as_str()).collect();
    let title_end = lower
        .iter()
        .position(|w| !matches!(*w, "at" | "on" | "by" | "due" | "@"))
        .map_or(lower.len(), |i| i + 1);
    let short_start = title_end.max(lower.len().saturating_sub(9));
    let repeat_start = lower
        .iter()
        .rposition(|w| matches!(*w, "every" | "daily" | "weekly" | "monthly" | "yearly"))
        .filter(|i| *i >= title_end && *i < short_start);
    for start in repeat_start.into_iter().chain(short_start..lower.len()) {
        let Some(s) = dates::schedule(&lower[start..], today) else {
            continue;
        };
        let kind = if s.repeat.is_some() {
            SpanKind::Repeat
        } else {
            SpanKind::Date
        };
        reading.date = Some(s.date);
        reading.time = s.time;
        reading.repeat = s.repeat;
        let mut previous = None;
        for (offset, (index, _)) in remaining[start..].iter().enumerate() {
            let token = &mut tokens[*index];
            let part = if s.clock_words.as_ref().is_some_and(|r| r.contains(&offset)) {
                SpanKind::Time
            } else {
                kind
            };
            if previous == index.checked_sub(1)
                && offset > 0
                && reading.spans.last().is_some_and(|span| span.kind == part)
            {
                reading
                    .spans
                    .last_mut()
                    .expect("preceding phrase")
                    .end_utf16 = token.end;
            } else {
                reading.spans.push(token.span(part))
            }
            token.consumed = true;
            previous = Some(*index);
        }
        break;
    }
    for token in tokens.iter().filter(|w| !w.consumed) {
        if !reading.title.is_empty() && !token.attach_punctuation {
            reading.title.push(' ')
        }
        reading.title.push_str(token.text)
    }
    reading.spans.sort_by_key(|s| s.start_utf16);
    Ok(reading)
}
