/// A short name that ends where its words do: "How does GPUI compare with
/// Tauri" of "How does GPUI compare with Tauri for a canvas application?".
fn whole_name(words: &str) -> Option<String> {
    const MOST: usize = 40;
    /// Words that lead on to what was left out.
    const LEADS_ON: &[&str] = &[
        "a", "an", "the", "and", "or", "of", "in", "on", "at", "to", "for", "from", "with", "by",
        "is", "are", "vs", "than", "under", "about", "between", "my", "der", "die", "das", "ein",
        "eine", "und", "oder", "von", "im", "mit", "für", "zu", "le", "la", "les", "de", "des",
        "et", "pour", "el", "los", "y", "con", "para", "un", "una", "i", "w", "z", "dla", "do",
    ];
    let line = words.lines().map(str::trim).find(|l| !l.is_empty())?;
    let mut name: Vec<&str> = Vec::new();
    let mut whole = true;
    for word in line.split_whitespace() {
        let bare = word.trim_end_matches([',', '.', ':', ';', '?', '!', '…']);
        let long = name.iter().map(|w| w.chars().count() + 1).sum::<usize>() + bare.chars().count();
        if long > MOST {
            if name.is_empty() {
                return Some(bare.chars().take(MOST - 1).chain(['…']).collect());
            }
            whole = false;
            break;
        }
        name.push(bare);
        // A clause ends here, and says enough.
        if bare.len() < word.len() && name.len() >= 2 {
            break;
        }
    }
    while !whole
        && name.len() > 1
        && name
            .last()
            .is_some_and(|w| LEADS_ON.contains(&w.to_lowercase().as_str()))
    {
        name.pop();
    }
    let name = name.join(" ").trim().to_owned();
    (!name.is_empty()).then_some(name)
}

/// A plan may use filename separators. The question tells us which hyphens
/// belong to a word and how to spell names such as GPUI or iPhone.
fn from_plan(line: &str, question: &str) -> Option<String> {
    let boundary = |c: char| !c.is_alphanumeric() && c != '-';
    let mut spellings = std::collections::HashMap::new();
    for word in question.split(boundary) {
        let word = word.trim_matches('-');
        if word.contains('-') || word.contains(char::is_uppercase) {
            spellings.insert(word.to_lowercase(), word);
        }
    }

    // Only the first few words can fit. Match the longest compound first.
    let line: String = line.chars().take(160).collect();
    let mut text = String::new();
    for part in line.split_inclusive(boundary) {
        let mut words = part.trim_end_matches(boundary).trim_matches('-');
        while !words.is_empty() {
            let mut word = words;
            let spelling = loop {
                if let Some(&known) = spellings.get(&word.to_lowercase()) {
                    break known;
                }
                let Some((shorter, _)) = word.rsplit_once('-') else {
                    break word;
                };
                word = shorter;
            };
            text.push_str(spelling);
            words = words[word.len()..].trim_start_matches('-');
            if !words.is_empty() {
                text.push(' ');
            }
        }
        if let Some(c) = part.chars().next_back().filter(|c| boundary(*c)) {
            text.push(if c == '_' { ' ' } else { c });
        }
    }
    whole_name(&text)
}

pub(super) fn workspace(plan: Option<&str>, question: &str) -> Option<String> {
    let mut name = plan
        .and_then(|p| p.lines().find(|line| !line.trim().is_empty()))
        .and_then(|line| from_plan(line.trim(), question))
        .or_else(|| whole_name(question))?;
    if let Some((at, first)) = name.char_indices().find(|(_, c)| c.is_alphabetic()) {
        let end = at + first.len_utf8();
        let mixed = name[end..]
            .chars()
            .take_while(|c| c.is_alphanumeric())
            .any(char::is_uppercase);
        if !mixed && first.is_lowercase() {
            name.replace_range(at..end, &first.to_uppercase().to_string());
        }
    }
    Some(name)
}

#[test]
fn plans_keep_the_language_and_spelling_of_the_question() {
    for (question, plan, expected) in [
        (
            "Find noise-cancelling headphones",
            "noise-cancelling-headphones",
            "Noise-cancelling headphones",
        ),
        (
            "Compare GPUI with Tauri",
            "gpui_and_tauri",
            "GPUI and Tauri",
        ),
        (
            "Welche Züge fahren nach Köln?",
            "züge-nach-köln",
            "Züge nach Köln",
        ),
        ("co zobaczyć w Łodzi?", "weekend_w_łodzi", "Weekend w Łodzi"),
        (
            "¿Qué ver en Málaga?",
            "qué-ver-en-málaga",
            "Qué ver en Málaga",
        ),
        (
            "Compare iPhone and Pixel",
            "iphone-vs-pixel",
            "iPhone vs Pixel",
        ),
        ("Find Sony WH-1000XM6", "sony-wh-1000xm6", "Sony WH-1000XM6"),
        ("kyoto", "kyoto", "Kyoto"),
        (
            "plan a trip",
            "a".repeat(8000).as_str(),
            &format!("A{}…", "a".repeat(38)),
        ),
    ] {
        assert_eq!(workspace(Some(plan), question).as_deref(), Some(expected));
    }
}
