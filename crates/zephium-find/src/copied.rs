//! What was copied, found the way a person remembers it: by its words, by
//! what it is, and by where it came from. When is worked out before.

use crate::fit::fold;

/// What is known of one thing that was copied.
#[derive(Clone, Copy, Debug, Default)]
pub struct Piece<'a> {
    pub text: &'a str,
    /// What people call its kind, the first one as it is shown.
    pub kinds: &'a [&'a str],
    pub app: &'a str,
    /// The title and the address of its page.
    pub page: &'a str,
    pub address: &'a str,
}

/// Words that only lead to the others.
const LEADING: [&str; 16] = [
    "a", "about", "an", "at", "by", "copied", "i", "in", "it", "my", "of", "on", "that", "the",
    "what", "with",
];

fn begins(text: &str, word: &str) -> bool {
    let before = |at: usize| text[..at].chars().next_back();
    text.match_indices(word)
        .any(|(at, _)| !before(at).is_some_and(char::is_alphanumeric))
}

/// The words as they are compared, once for all pieces.
pub struct Asked {
    whole: String,
    /// Each word, and whether it can only be where the thing came from.
    words: Vec<(String, bool)>,
}

impl Asked {
    pub fn new(words: &str) -> Self {
        let whole = fold(words.trim());
        let mut from = false;
        let mut asked = Vec::new();
        for word in whole.split_whitespace() {
            if word == "from" {
                from = true;
            } else {
                asked.push((word.to_owned(), from));
            }
        }
        // They count when nothing else is said.
        let says = |(word, _): &(String, bool)| !LEADING.contains(&word.as_str());
        if asked.iter().any(says) {
            asked.retain(says);
        }
        Self {
            whole,
            words: asked,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// How well it fits; nothing when one of the words is nowhere.
    pub fn fits(&self, piece: &Piece) -> Option<f32> {
        let text = fold(piece.text);
        let source = fold(&format!("{} {} {}", piece.app, piece.page, piece.address));
        if text.contains(&self.whole) {
            let at_start = text.starts_with(&self.whole);
            return Some(if at_start { 100. } else { 90. });
        }
        let mut least = f32::MAX;
        for (word, from) in &self.words {
            let named = |kind: &&str| {
                let one = word.strip_suffix('s').unwrap_or(word);
                word.len() > 2 && (kind.starts_with(word.as_str()) || **kind == *one)
            };
            let fit = if !from && piece.kinds.iter().any(named) {
                80.
            } else if !from && begins(&text, word) {
                70.
            } else if begins(&source, word) {
                65.
            } else if !from && word.len() > 2 && text.contains(word.as_str()) {
                30.
            } else {
                return None;
            };
            least = least.min(fit);
        }
        (least < f32::MAX).then_some(least)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_found_the_way_it_is_remembered() {
        let link = Piece {
            text: "https://example.com/walking-boots",
            kinds: &["link", "address", "url"],
            app: "Zephium",
            page: "Walking boots, low",
            address: "example.com/shop",
        };
        let colour = Piece {
            text: "#FF8800",
            kinds: &["colour", "color"],
            app: "Figma",
            ..Default::default()
        };
        let picture = Piece {
            kinds: &["picture", "image", "photo", "screenshot"],
            app: "Preview",
            ..Default::default()
        };
        let all = [link, colour, picture];
        let found = |words: &str| -> Vec<usize> {
            let asked = Asked::new(words);
            let fits = |i: &usize| asked.fits(&all[*i]).is_some();
            (0..all.len()).filter(fits).collect()
        };
        for (words, wanted) in [
            ("link", vec![0]),
            ("links from zephium", vec![0]),
            ("the link i copied", vec![0]),
            ("boots", vec![0]),
            ("from figma", vec![1]),
            ("colors", vec![1]),
            ("ff88", vec![1]),
            ("pictures", vec![2]),
            ("image from preview", vec![2]),
            ("picture from figma", vec![]),
            ("from boots", vec![0]),
            ("from ff8800", vec![]),
        ] {
            assert_eq!(found(words), wanted, "{words}");
        }
    }
}
