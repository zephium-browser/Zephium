use super::*;

pub(super) fn citations(words: &str, sources: &[Source], request: &str) -> (String, Vec<Citation>) {
    let mut ids = vec![];
    let mut out = String::new();
    let mut tail = words;
    while let Some((before, after)) = tail.split_once('[') {
        out.push_str(before);
        tail = after;
        if let Some((digits, rest)) = after.split_once(']')
            && !digits.is_empty()
            && digits.bytes().all(|b| b.is_ascii_digit())
        {
            if let Ok(id) = digits.parse::<Citation>()
                && let Some(s) = sources.get(usize::from(id).wrapping_sub(1))
                && (s.page.is_some()
                    || !matches!(s.kind, CardKind::Search(_) | CardKind::Answer(_)))
                && (ids.contains(&id) || ids.len() < 16)
                && answer::unsourced_amount(
                    before.rsplit(". ").next().unwrap_or(before),
                    [s],
                    request,
                )
                .is_none()
            {
                if !ids.contains(&id) {
                    ids.push(id);
                }
                out.push_str(&format!("[{id}]"));
            }
            tail = rest;
        } else {
            out.push('[');
        }
    }
    out.push_str(tail);
    (out.trim().to_owned(), ids)
}

fn bullet(line: &str) -> Option<&str> {
    line.strip_prefix("- ")
        .or_else(|| line.strip_prefix("* "))
        .or_else(|| line.strip_prefix("• "))
        .or_else(|| {
            let (n, s) = line.split_once(". ")?;
            n.parse::<u16>().ok().map(|_| s)
        })
}

fn structured(lines: &[&str], sources: &[Source], request: &str) -> Option<Part> {
    if lines.len() < 2 || lines.len() > 64 {
        return None;
    }
    if bullet(lines[0]).is_some() {
        let mut items = vec![];
        for line in lines {
            let (text, ids) = citations(bullet(line)?, sources, request);
            if !safe(&text, 2048) || ids.len() > 1 {
                return None;
            }
            items.push(Fact {
                text,
                source: ids.first().copied().unwrap_or(0),
            });
        }
        return Some(Part::Plan {
            title: String::new(),
            days: false,
            tasks: false,
            items,
        });
    }
    let cells = |line: &str| {
        line.trim_matches('|')
            .split('|')
            .map(|s| s.trim().to_owned())
            .collect::<Vec<_>>()
    };
    let columns = cells(lines[0]);
    if lines.len() < 3
        || !(2..=12).contains(&columns.len())
        || !lines[1].contains('-')
        || !lines[1].chars().all(|c| " |:-".contains(c))
    {
        return None;
    }
    let mut rows = vec![];
    for line in &lines[2..] {
        let row = cells(line);
        if row.len() != columns.len() || row.iter().any(|s| !safe(s, 64)) {
            return None;
        }
        rows.push(row.into_iter().map(Cell::Label).collect());
    }
    Some(Part::Table {
        title: String::new(),
        rows,
        columns,
        units: vec![],
        pick: None,
    })
}

impl<H: Host + Checkpoints + 'static> Run<H> {
    pub(super) async fn speak(&mut self, text: &str) -> Result<()> {
        if !safe(text, 32768) {
            return Ok(());
        }
        let (clean, _) = citations(text, &self.state.sources, &self.state.request.words);
        let mut lines = clean.lines().map(str::trim).peekable();
        while let Some(line) = lines.next() {
            if line.is_empty() {
                continue;
            }
            let kind = |s: &str| (bullet(s).is_some(), s.starts_with('|'));
            let mut group = vec![line];
            while lines
                .peek()
                .is_some_and(|s| !s.is_empty() && kind(s) == kind(line))
            {
                if let Some(next) = lines.next() {
                    group.push(next);
                }
            }
            let mut words = group.join("\n");
            while !words.is_empty() {
                if self.answer().blocks().len() >= 64 {
                    return Ok(());
                }
                let id = (100..=u16::MAX)
                    .find(|n| !self.answer().blocks().iter().any(|b| b.id == *n))
                    .ok_or(Error::Capacity)?;
                let end = words.floor_char_boundary(4096);
                let (text, sources) = citations(
                    &words[..end],
                    &self.state.sources,
                    &self.state.request.words,
                );
                if !text.is_empty() {
                    let part = if end == words.len() {
                        structured(&group, &self.state.sources, &self.state.request.words)
                    } else {
                        None
                    };
                    let plain = Part::Text {
                        title: String::new(),
                        text,
                        sources,
                        cases: vec![],
                        values: vec![],
                    };
                    if self.answer().blocks().iter().any(|b| b.part == plain) {
                        words.drain(..end);
                        continue;
                    }
                    let prepare = |part| {
                        let mut answer = self.answer().clone();
                        answer.put(Block { id, part })?;
                        let outputs =
                            answer.render(&self.state.sources, &self.state.request.words)?;
                        Ok((answer, outputs))
                    };
                    let (answer, values) = match part
                        .map(&prepare)
                        .unwrap_or(Err(Error::Invalid))
                        .or_else(|_| prepare(plain))
                    {
                        Ok(shown) => shown,
                        Err(Error::Invalid | Error::Capacity) if self.has_answer() => return Ok(()),
                        Err(e) => return Err(e),
                    };
                    if !self.written {
                        self.written = true;
                        self.log(Activity::Writing);
                    }
                    self.show_answer(answer, values, id).await?;
                }
                words.drain(..end);
            }
        }
        Ok(())
    }
}
