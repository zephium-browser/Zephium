//! A table is kept as a note: an optional `# title`, one pipe table as GitHub
//! writes it, and whatever text follows. A file that would lose something by
//! being read this way is not read, and stays an ordinary note.
//!
//! In a cell `\|` is a pipe and `<br>` a new line. Spaces at either end, which
//! the table form would drop, are written as `&#32;` and `&#9;`.

use super::MAX_NOTE_BYTES;

pub const MAX_TABLE_ROWS: usize = 2_000;
pub const MAX_TABLE_COLUMNS: usize = 64;
pub const MAX_CELL_BYTES: usize = 8 * 1024;

/// The side the words of a column stand on, where the file says so.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Alignment {
    #[default]
    None,
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub align: Alignment,
}

/// Lines in cells are parted by `\n`. Every row has a cell for each column.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// One line, or nothing.
    pub title: String,
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<String>>,
    /// What follows the table, exactly as it stands.
    pub rest: String,
}

/// One line of a text, without its ending, and where the next one begins.
fn line_at(text: &str, at: usize) -> Option<(&str, usize)> {
    let tail = text.get(at..).filter(|tail| !tail.is_empty())?;
    let (line, next) = match tail.find('\n') {
        Some(end) => (&tail[..end], at + end + 1),
        None => (tail, text.len()),
    };
    Some((line.strip_suffix('\r').unwrap_or(line), next))
}

/// More than three spaces in front make a line a piece of code.
fn indented(line: &str) -> bool {
    line.starts_with("    ") || line.starts_with('\t')
}

/// The cells of a line, still as written. None where no pipe parts them.
fn split_row(line: &str) -> Option<Vec<&str>> {
    let line = line.trim_matches([' ', '\t']);
    let mut cells = Vec::new();
    let mut from = 0;
    let mut chars = line.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '|' => {
                cells.push(&line[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    if cells.is_empty() {
        return None;
    }
    // A pipe at either end only frames the line.
    let tail = &line[from..];
    if !tail.is_empty() {
        cells.push(tail);
    }
    if line.starts_with('|') {
        cells.remove(0);
    }
    Some(cells)
}

fn delimiter(cell: &str) -> Option<Alignment> {
    let cell = cell.trim_matches([' ', '\t']);
    let left = cell.starts_with(':');
    let right = cell.ends_with(':');
    let dashes = cell.strip_prefix(':').unwrap_or(cell);
    let dashes = dashes.strip_suffix(':').unwrap_or(dashes);
    if dashes.is_empty() || !dashes.bytes().all(|b| b == b'-') {
        return None;
    }
    Some(match (left, right) {
        (true, true) => Alignment::Center,
        (true, false) => Alignment::Left,
        (false, true) => Alignment::Right,
        (false, false) => Alignment::None,
    })
}

/// How long the line break tag at the start of `text` is.
fn break_tag(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    if !bytes.get(..3)?.eq_ignore_ascii_case(b"<br") {
        return None;
    }
    let mut at = 3;
    while bytes.get(at) == Some(&b' ') {
        at += 1;
    }
    if bytes.get(at) == Some(&b'/') {
        at += 1;
    }
    (bytes.get(at) == Some(&b'>')).then_some(at + 1)
}

/// A space or a tab written out so that it is kept.
fn kept_blank(text: &str) -> Option<(char, usize)> {
    [("&#32;", ' '), ("&#9;", '\t')]
        .into_iter()
        .find(|(written, _)| text.starts_with(written))
        .map(|(written, blank)| (blank, written.len()))
}

/// What a backslash before `text` keeps from being read as something else.
fn escapable(text: &str) -> bool {
    text.starts_with(['\\', '|']) || break_tag(text).is_some() || kept_blank(text).is_some()
}

fn read_cell(written: &str) -> String {
    let written = written.trim_matches([' ', '\t']);
    let mut value = String::with_capacity(written.len());
    let mut at = 0;
    while let Some(c) = written[at..].chars().next() {
        let tail = &written[at..];
        if c == '\\' && escapable(&tail[1..]) {
            // The character it keeps is taken as it is.
            let kept = tail[1..].chars().next().unwrap_or('\\');
            value.push(kept);
            at += 1 + kept.len_utf8();
        } else if let Some(length) = break_tag(tail) {
            value.push('\n');
            at += length;
        } else if let Some((blank, length)) = kept_blank(tail) {
            value.push(blank);
            at += length;
        } else {
            value.push(c);
            at += c.len_utf8();
        }
    }
    value
}

fn breaks(value: &str) -> String {
    value.replace("\r\n", "\n").replace('\r', "\n")
}

fn write_cell(value: &str, out: &mut String) {
    let value = breaks(value);
    let blank = |c: char| c == ' ' || c == '\t';
    let start = value.len() - value.trim_start_matches(blank).len();
    let end = value.trim_end_matches(blank).len();
    for (at, c) in value.char_indices() {
        let edge = at < start || at >= end;
        match c {
            ' ' if edge => out.push_str("&#32;"),
            '\t' if edge => out.push_str("&#9;"),
            '\n' => out.push_str("<br>"),
            '|' => out.push_str("\\|"),
            '\\' => {
                let next = at + 1;
                let misread = next == value.len()
                    || next == end
                    || value[next..].starts_with('\n')
                    || escapable(&value[next..]);
                out.push_str(if misread { "\\\\" } else { "\\" });
            }
            '<' if break_tag(&value[at..]).is_some() => out.push_str("\\<"),
            '&' if kept_blank(&value[at..]).is_some() => out.push_str("\\&"),
            c => out.push(c),
        }
    }
}

fn read_title(line: &str) -> Option<String> {
    let line = line.trim_start_matches(' ');
    let words = line.strip_prefix('#')?;
    if !words.is_empty() && !words.starts_with([' ', '\t']) {
        return None;
    }
    let mut words = words.trim_matches([' ', '\t']);
    // A heading may be closed by more marks, which are not part of it.
    let open = words.trim_end_matches('#');
    if open.len() < words.len() && (open.is_empty() || open.ends_with([' ', '\t'])) {
        words = open.trim_end_matches([' ', '\t']);
    }
    Some(match words.strip_suffix("\\#") {
        Some(head) => format!("{head}#"),
        None => words.to_owned(),
    })
}

impl Table {
    /// The table of a note that is nothing else. Such a note is a table.
    pub fn whole(markdown: &str) -> Option<Self> {
        Self::parse(markdown).filter(|table| table.rest.trim().is_empty())
    }

    /// Reads a table note. None where the text is something else, or holds more
    /// than a table may.
    pub fn parse(markdown: &str) -> Option<Self> {
        if markdown.len() > MAX_NOTE_BYTES {
            return None;
        }
        let text = markdown.strip_prefix('\u{feff}').unwrap_or(markdown);
        let mut at = 0;
        let mut title = None;
        let (head, mut at) = loop {
            let (line, next) = line_at(text, at)?;
            at = next;
            if line.trim().is_empty() {
                continue;
            }
            if indented(line) {
                return None;
            }
            match read_title(line) {
                Some(words) if title.is_none() => title = Some(words),
                Some(_) => return None,
                None => break (line, at),
            }
        };
        let framed = head.trim_start().starts_with('|');
        let names = split_row(head)?;
        let (ruled, next) = line_at(text, at)?;
        if indented(ruled) {
            return None;
        }
        let ruled = split_row(ruled)
            .unwrap_or_else(|| vec![ruled])
            .into_iter()
            .map(delimiter)
            .collect::<Option<Vec<_>>>()?;
        at = next;
        if names.is_empty() || names.len() != ruled.len() || names.len() > MAX_TABLE_COLUMNS {
            return None;
        }
        let mut columns: Vec<Column> = names
            .into_iter()
            .zip(ruled)
            .map(|(name, align)| Column {
                name: read_cell(name),
                align,
            })
            .collect();
        let mut rows: Vec<Vec<String>> = Vec::new();
        while let Some((line, next)) = line_at(text, at) {
            let bare = line.trim_start();
            if bare.is_empty() || indented(line) {
                break;
            }
            // A table framed by pipes ends where the frame does; an unframed
            // one also ends where another kind of block begins.
            let other = !bare.starts_with('|')
                && (framed
                    || bare.starts_with(['#', '>'])
                    || ["```", "~~~", "- ", "* ", "+ "]
                        .iter()
                        .any(|mark| bare.starts_with(mark)));
            let Some(cells) = (!other).then(|| split_row(line)).flatten() else {
                break;
            };
            if rows.len() == MAX_TABLE_ROWS {
                return None;
            }
            let mut cells: Vec<String> = cells.into_iter().map(read_cell).collect();
            // Nothing written is dropped: a cell past the last column makes one.
            while cells.len() > columns.len() && cells.last().is_some_and(String::is_empty) {
                cells.pop();
            }
            if cells.len() > MAX_TABLE_COLUMNS {
                return None;
            }
            if cells.len() > columns.len() {
                columns.resize_with(cells.len(), Column::default);
            }
            rows.push(cells);
            at = next;
        }
        for row in &mut rows {
            row.resize(columns.len(), String::new());
        }
        let after = &text[at..];
        let rest = after
            .strip_prefix("\r\n")
            .or_else(|| after.strip_prefix('\n'))
            .unwrap_or(after);
        let table = Self {
            title: title.unwrap_or_default(),
            columns,
            rows,
            rest: rest.to_owned(),
        };
        table.fits().then_some(table)
    }

    /// Whether it holds no more than a table may.
    pub fn fits(&self) -> bool {
        let cell = |value: &String| value.len() <= MAX_CELL_BYTES;
        self.columns.len() <= MAX_TABLE_COLUMNS
            && self.rows.len() <= MAX_TABLE_ROWS
            && self.columns.iter().all(|column| cell(&column.name))
            && self
                .rows
                .iter()
                .all(|row| row.len() <= MAX_TABLE_COLUMNS && row.iter().all(cell))
    }

    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        let title = breaks(&self.title).replace('\n', " ");
        let title = title.trim();
        if !title.is_empty() {
            out.push_str("# ");
            match title.strip_suffix('#') {
                Some(head) => {
                    out.push_str(head);
                    out.push_str("\\#");
                }
                None => out.push_str(title),
            }
            out.push_str("\n\n");
        }
        let wide = self
            .rows
            .iter()
            .map(Vec::len)
            .fold(self.columns.len().max(1), usize::max);
        let mut line = |cells: &mut dyn Iterator<Item = &str>| {
            out.push('|');
            for cell in cells.chain(std::iter::repeat("")).take(wide) {
                out.push(' ');
                write_cell(cell, &mut out);
                out.push_str(" |");
            }
            out.push('\n');
        };
        line(&mut self.columns.iter().map(|column| column.name.as_str()));
        let ruled = (0..wide).map(|at| match self.columns.get(at).map(|c| c.align) {
            Some(Alignment::Left) => ":---",
            Some(Alignment::Center) => ":---:",
            Some(Alignment::Right) => "---:",
            _ => "---",
        });
        line(&mut ruled.into_iter());
        for row in &self.rows {
            line(&mut row.iter().map(String::as_str));
        }
        if !self.rest.is_empty() {
            out.push('\n');
            out.push_str(&self.rest);
        }
        out
    }

    /// Reads text whose cells are parted by tabs or by commas, as a
    /// spreadsheet copies it. The first line names the columns.
    pub fn from_separated(text: &str) -> Option<Self> {
        if text.len() > MAX_NOTE_BYTES {
            return None;
        }
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let tabbed = first_line_has_tab(text);
        let mut records = records(text, if tabbed { '\t' } else { ',' });
        let wide = records.iter().map(Vec::len).max()?;
        // A sentence with commas in it is no table.
        if wide < 2
            || (!tabbed && (records.len() < 2 || records.iter().any(|record| record.len() != wide)))
        {
            return None;
        }
        if wide > MAX_TABLE_COLUMNS || records.len() > MAX_TABLE_ROWS + 1 {
            return None;
        }
        for record in &mut records {
            record.resize(wide, String::new());
        }
        let mut records = records.into_iter();
        let columns = records
            .next()?
            .into_iter()
            .map(|name| Column {
                name,
                align: Alignment::None,
            })
            .collect();
        let table = Self {
            columns,
            rows: records.collect(),
            ..Self::default()
        };
        table.fits().then_some(table)
    }
}

fn first_line_has_tab(text: &str) -> bool {
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            '\t' if !quoted => return true,
            '\n' | '\r' if !quoted => return false,
            _ => {}
        }
    }
    // A quote that never closes hides nothing.
    quoted && text.lines().next().is_some_and(|line| line.contains('\t'))
}

/// A field in quotes at the start of `text`, and how much of it that took. None
/// where the quotes do not frame a whole field.
fn quoted(text: &str, parting: char) -> Option<(String, usize)> {
    let mut value = String::new();
    let mut at = 1;
    loop {
        let close = at + text.get(at..)?.find('"')?;
        value.push_str(&text[at..close]);
        let after = &text[close + 1..];
        if after.starts_with('"') {
            value.push('"');
            at = close + 2;
        } else if after.is_empty() || after.starts_with([parting, '\n', '\r']) {
            return Some((breaks(&value), close + 1));
        } else {
            return None;
        }
    }
}

fn records(text: &str, parting: char) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let mut record = Vec::new();
    let mut at = 0;
    // Spaces after a comma are the writer's habit, not part of the field.
    let spaced = parting == ',';
    while at < text.len() {
        let mut from = at;
        if spaced {
            from += text[at..].len() - text[at..].trim_start_matches(' ').len();
        }
        let framed = text[from..]
            .starts_with('"')
            .then(|| quoted(&text[from..], parting))
            .flatten();
        let (value, end) = match framed {
            Some((value, length)) => (value, from + length),
            None => {
                let end = text[at..]
                    .find([parting, '\n', '\r'])
                    .map_or(text.len(), |end| at + end);
                let value = &text[at..end];
                let value = if spaced {
                    value.trim_matches(' ')
                } else {
                    value
                };
                (value.to_owned(), end)
            }
        };
        record.push(value);
        let tail = &text[end..];
        if tail.starts_with(parting) {
            at = end + 1;
            if at == text.len() {
                record.push(String::new());
            }
        } else {
            at = end + if tail.starts_with("\r\n") { 2 } else { 1 };
            records.push(std::mem::take(&mut record));
        }
    }
    if !record.is_empty() {
        records.push(record);
    }
    records
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(name: &str, align: Alignment) -> Column {
        Column {
            name: name.into(),
            align,
        }
    }

    fn one(value: &str) -> Table {
        Table {
            columns: vec![column(value, Alignment::None)],
            rows: vec![vec![value.into()]],
            ..Table::default()
        }
    }

    fn round(table: &Table) {
        let written = table.to_markdown();
        assert_eq!(Table::parse(&written).as_ref(), Some(table), "{written:?}");
    }

    #[test]
    fn a_table_note_reads_as_it_was_written() {
        let table = Table {
            title: "Laptops".into(),
            columns: vec![
                column("Name", Alignment::None),
                column("Price", Alignment::Right),
                column("Size", Alignment::Center),
                column("", Alignment::Left),
            ],
            rows: vec![
                vec!["Air".into(), "$999".into(), "13\"".into(), "".into()],
                vec!["".into(), "".into(), "".into(), "".into()],
            ],
            rest: "Notes below.\n\n| not | rows |\n".into(),
        };
        assert_eq!(
            table.to_markdown(),
            "# Laptops\n\n| Name | Price | Size |  |\n| --- | ---: | :---: | :--- |\n\
             | Air | $999 | 13\" |  |\n|  |  |  |  |\n\nNotes below.\n\n| not | rows |\n"
        );
        round(&table);
    }

    #[test]
    fn any_cell_comes_back_as_it_was() {
        let parts = [
            "", "a", " ", "\t", "|", "\\", "\n", "<br>", "<BR />", "&#32;", "&#9;", "*", "#", "é",
            "<", "&", "-",
        ];
        for first in parts {
            for second in parts {
                for third in parts {
                    round(&one(&format!("{first}{second}{third}")));
                }
            }
        }
    }

    #[test]
    fn a_title_keeps_its_marks() {
        for title in ["C#", "#", "a #", "# #", "a\\#", "one | two", "\\"] {
            let mut table = one("x");
            table.title = title.into();
            round(&table);
        }
        let closed = Table::parse("## no\n\n| a |\n| - |\n");
        assert_eq!(closed, None);
        let closed = Table::parse("# Closed ##\n| a |\n| - |\n").unwrap();
        assert_eq!(closed.title, "Closed");
    }

    #[test]
    fn written_by_hand_it_is_still_read() {
        let table = Table::parse(
            "\u{feff}\r\n# Mixed\r\nName | Note\r\n:-- | --:\r\na\\|b | one<br/>two\r\n\
             only\\*this |\r\nx | y | z | \r\n- a | list\r\nafter\r\n",
        )
        .unwrap();
        assert_eq!(table.title, "Mixed");
        assert_eq!(table.columns.len(), 3);
        assert_eq!(table.columns[1].align, Alignment::Right);
        assert_eq!(table.columns[2], column("", Alignment::None));
        assert_eq!(table.rows[0], ["a|b", "one\ntwo", ""]);
        assert_eq!(table.rows[1], ["only\\*this", "", ""]);
        assert_eq!(table.rows[2], ["x", "y", "z"]);
        assert_eq!(table.rest, "- a | list\r\nafter\r\n");
        assert_eq!(Table::parse(&table.to_markdown()), Some(table));
    }

    #[test]
    fn text_right_after_a_framed_table_is_kept_as_text() {
        let table = Table::parse("| a |\n|---|\n| 1 |\nthen words\n").unwrap();
        assert_eq!(table.rows, [["1"]]);
        assert_eq!(table.rest, "then words\n");
        round(&table);
    }

    #[test]
    fn rest_keeps_its_own_blank_lines() {
        for rest in ["\n", "\n\ntext", "text", "  | a |\n", "    code\n"] {
            let mut table = one("x");
            table.rest = rest.into();
            round(&table);
        }
    }

    #[test]
    fn what_is_not_a_table_note_is_refused() {
        for text in [
            "",
            "# Only a title",
            "Words first.\n\n| a |\n|---|\n",
            "| a | b |\n",
            "| a | b |\n| --- |\n",
            "| a |\n| no |\n",
            "a\n---\n",
            "    | a |\n    |---|\n",
            "---\nkind: x\n---\n| a |\n|---|\n",
        ] {
            assert_eq!(Table::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn more_than_a_table_holds_is_refused_and_never_cut() {
        let head = "| a |\n|---|\n";
        let most = format!("{head}{}", "| 1 |\n".repeat(MAX_TABLE_ROWS));
        assert_eq!(Table::parse(&most).unwrap().rows.len(), MAX_TABLE_ROWS);
        assert_eq!(Table::parse(&format!("{most}| 1 |\n")), None);
        let wide =
            |columns: usize| format!("|{}\n|{}\n", " a |".repeat(columns), " - |".repeat(columns));
        assert!(Table::parse(&wide(MAX_TABLE_COLUMNS)).is_some());
        assert_eq!(Table::parse(&wide(MAX_TABLE_COLUMNS + 1)), None);
        let cell = |bytes: usize| format!("{head}| {} |\n", "x".repeat(bytes));
        assert!(Table::parse(&cell(MAX_CELL_BYTES)).is_some());
        assert_eq!(Table::parse(&cell(MAX_CELL_BYTES + 1)), None);
        assert_eq!(
            Table::parse(&format!("{head}\n{}", "x".repeat(MAX_NOTE_BYTES))),
            None
        );
    }

    #[test]
    fn pasted_tabs_and_commas_make_a_table() {
        let tabbed =
            Table::from_separated("Name\tPrice\r\n\"Two\nlines\"\t\"1,200\"\r\nlast\t\r\n")
                .unwrap();
        assert_eq!(tabbed.columns[1].name, "Price");
        assert_eq!(tabbed.rows, [["Two\nlines", "1,200"], ["last", ""]]);
        let commas = Table::from_separated("a, b, c\n\"x, y\", \"say \"\"hi\"\"\", z").unwrap();
        assert_eq!(commas.columns.len(), 3);
        assert_eq!(commas.rows, [["x, y", "say \"hi\"", "z"]]);
        let quote = Table::from_separated("a\tb\n\"open\t2\n").unwrap();
        assert_eq!(quote.rows, [["\"open", "2"]]);
        let uneven = Table::from_separated("a\tb\n1\n1\t2\t3").unwrap();
        assert_eq!(uneven.columns.len(), 3);
        assert_eq!(uneven.rows, [["1", "", ""], ["1", "2", "3"]]);
        round(&tabbed);
    }

    #[test]
    fn prose_and_single_columns_are_no_table() {
        for text in [
            "",
            "one",
            "Hello, world",
            "one\ntwo\nthree",
            "Yes, and.\nNo.",
        ] {
            assert_eq!(Table::from_separated(text), None, "{text:?}");
        }
        let wide = vec!["a"; MAX_TABLE_COLUMNS + 1].join("\t");
        assert_eq!(Table::from_separated(&wide), None);
        let long = "a\tb\n".repeat(MAX_TABLE_ROWS + 2);
        assert_eq!(Table::from_separated(&long), None);
    }
}
