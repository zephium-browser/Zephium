//! What a copied text is, by nothing but the text. A secret is one that looks
//! like it: a key, a token, a card's number, or one word nobody would write.
use serde::{Deserialize, Serialize};
use url::{form_urlencoded, Url};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Text,
    Link,
    Colour,
    Code,
    Table,
    Picture,
    Files,
    /// It looks like a secret.
    Secret,
}

pub fn of(text: &str) -> Kind {
    let one = text.trim();
    if colour(one).is_some() {
        Kind::Colour
    } else if is_secret(one) || secret_site(one).is_some() {
        Kind::Secret
    } else if link(one).is_some() {
        Kind::Link
    } else if is_table(text) {
        Kind::Table
    } else if is_code(text) {
        Kind::Code
    } else {
        Kind::Text
    }
}

/// The address, when the text is nothing else.
pub fn link(one: &str) -> Option<Url> {
    if one.len() > 4096 {
        return None;
    }
    address(one).filter(|url| url.password().is_none())
}

fn address(one: &str) -> Option<Url> {
    if one.len() > 64 << 10 || one.contains(char::is_whitespace) {
        return None;
    }
    let url = Url::parse(one).ok()?;
    let whole = matches!(url.scheme(), "http" | "https") && url.host_str().is_some();
    whole.then_some(url)
}

/// Where a link goes that lets in whoever has it: one to sign in with, or to
/// choose a new password.
pub fn secret_site(text: &str) -> Option<String> {
    let url = address(text.trim())?;
    let carries = |part: &str| {
        form_urlencoded::parse(part.as_bytes())
            .any(|(name, value)| is_token(&name) || opens(&name, &value))
    };
    // Some sites have a query of their own behind the mark.
    let after = url.fragment().unwrap_or_default();
    let after = after.rsplit_once('?').map_or(after, |(_, own)| own);
    let secret = url.password().is_some()
        || is_token(url.username())
        || carries(url.query().unwrap_or_default())
        || carries(after);
    let site = url.host_str()?;
    secret.then(|| site.strip_prefix("www.").unwrap_or(site).to_owned())
}

/// Whether what stands under this name in an address is a secret. Neither the
/// name nor the value says it alone.
fn opens(name: &str, value: &str) -> bool {
    if is_token(value) {
        return true;
    }
    let name = name.to_ascii_lowercase();
    let last = name.rsplit(['_', '-', '.']).next().unwrap_or_default();
    let long = value.chars().count();
    let digits = value.bytes().all(|b| b.is_ascii_digit());
    // Words and numbers as people write them, with signs between them.
    let written = value.split(['-', '_', '.', ' ']).all(|part| {
        let small = part.get(1..).unwrap_or_default();
        let word = small.bytes().all(|b| b.is_ascii_lowercase())
            || part.bytes().all(|b| b.is_ascii_uppercase());
        (word && part.len() <= 20) || part.bytes().all(|b| b.is_ascii_digit())
    });
    match last {
        "password" | "secret" => long >= 6 && (long >= 10 || !written),
        "otp" => (4..=10).contains(&long) && digits || long >= 6 && !written,
        "token" | "sig" | "signature" => long >= 6 && (digits || !written),
        "code" if name == "code" && digits => (6..=10).contains(&long),
        "code" if name != "code" => false,
        "code" | "key" => long >= 12 && !written || is_made_word(value),
        _ => false,
    }
}

/// Red, green, blue and how much covers what is below, from 0 to 1.
pub fn colour(one: &str) -> Option<[f32; 4]> {
    if let Some(hex) = one.strip_prefix('#') {
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let twice = matches!(hex.len(), 3 | 4);
        if !twice && !matches!(hex.len(), 6 | 8) {
            return None;
        }
        let side = if twice { 1 } else { 2 };
        let mut all = [1.; 4];
        for (part, at) in all.iter_mut().zip((0..hex.len()).step_by(side)) {
            let value = u8::from_str_radix(&hex[at..at + side], 16).ok()?;
            *part = f32::from(if twice { value * 17 } else { value }) / 255.;
        }
        return Some(all);
    }
    let (name, rest) = one.split_once('(')?;
    let name = name.to_ascii_lowercase();
    let parts: Vec<&str> = rest
        .strip_suffix(')')?
        .split([',', ' ', '/'])
        .filter(|part| !part.is_empty())
        .collect();
    if !matches!(parts.len(), 3 | 4) {
        return None;
    }
    let share = |part: &str, whole: f32| -> Option<f32> {
        let value = match part.strip_suffix('%') {
            Some(part) => part.parse::<f32>().ok()? / 100.,
            None => part.parse::<f32>().ok()? / whole,
        };
        (0. ..=1.).contains(&value).then_some(value)
    };
    let cover = parts.get(3).map_or(Some(1.), |part| share(part, 1.))?;
    match name.as_str() {
        "rgb" | "rgba" => Some([
            share(parts[0], 255.)?,
            share(parts[1], 255.)?,
            share(parts[2], 255.)?,
            cover,
        ]),
        "hsl" | "hsla" => {
            let turn = parts[0].trim_end_matches("deg").parse::<f32>().ok()?;
            let (full, light) = (share(parts[1], 100.)?, share(parts[2], 100.)?);
            let far = full * light.min(1. - light);
            let at = |n: f32| {
                let k = (n + turn.rem_euclid(360.) / 30.) % 12.;
                light - far * (k - 3.).min(9. - k).clamp(-1., 1.)
            };
            Some([at(0.), at(8.), at(4.), cover])
        }
        _ => None,
    }
}

fn is_table(text: &str) -> bool {
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let cells = |line: &str| line.matches('\t').count();
    let Some(first) = lines.next().map(cells) else {
        return false;
    };
    let mut more = lines.take(20).map(cells).peekable();
    first > 0 && more.peek().is_some() && more.all(|many| many == first)
}

fn is_code(text: &str) -> bool {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let line = |line: &&str| {
        let end = line.trim_end();
        let begin = line.trim_start();
        end.ends_with([';', '{', '}', '(', '['])
            || end.ends_with("},")
            || end.ends_with("=>")
            || [
                "fn ",
                "def ",
                "const ",
                "let ",
                "import ",
                "#include",
                "//",
                "<div",
                "</",
                "function ",
                "class ",
                "SELECT ",
                "$ ",
            ]
            .iter()
            .any(|word| begin.starts_with(word))
    };
    let like = lines.iter().take(60).filter(|l| line(l)).count();
    let of = lines.len().min(60);
    match of {
        0 => false,
        1 => {
            let one = lines[0].trim();
            like == 1 && one.contains(['(', '=', '{', '<']) && one.contains([';', '}', '>', ')'])
        }
        _ => like * 5 >= of * 2,
    }
}

fn is_secret(one: &str) -> bool {
    if one.len() > 64 << 10 {
        return false;
    }
    (one.contains("-----BEGIN ") && one.contains("PRIVATE KEY"))
        || one
            .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '=' | ',' | ';'))
            .any(is_token)
        || is_card(one)
        || is_made_word(one)
}

/// Keys and tokens say what they are in how they begin.
fn is_token(word: &str) -> bool {
    const BEGIN: [&str; 14] = [
        "sk-",
        "sk_",
        "rk_",
        "pk_live",
        "ghp_",
        "gho_",
        "ghs_",
        "github_pat_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "AKIA",
        "AIza",
        "ya29.",
    ];
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    if word.len() < 20 || !word.chars().all(plain) {
        return false;
    }
    let digit = word.bytes().any(|b| b.is_ascii_digit());
    // Three parts, of which the first two are sealed objects.
    let signed = word.starts_with("eyJ") && word.matches('.').count() == 2;
    signed || (digit && BEGIN.iter().any(|begin| word.starts_with(begin)))
}

fn is_card(one: &str) -> bool {
    if !one
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b' ' | b'-'))
    {
        return false;
    }
    let digits: Vec<u32> = one.chars().filter_map(|c| c.to_digit(10)).collect();
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, digit)| match (i % 2, digit * 2) {
            (0, _) => *digit,
            (_, twice) => twice / 10 + twice % 10,
        })
        .sum();
    (13..=19).contains(&digits.len()) && sum > 0 && sum.is_multiple_of(10)
}

/// One word with everything in it that passwords are asked to have, or letters
/// and digits in no order anybody would write.
fn is_made_word(one: &str) -> bool {
    let long = one.chars().count();
    if !(8..=128).contains(&long) || one.contains(char::is_whitespace) || !one.is_ascii() {
        return false;
    }
    // Addresses, paths, calls and names of files are written like this.
    if one.contains(['/', '\\', '(', ')', '<', '>'])
        || one.contains("::")
        || (one.contains('@') && one.contains('.'))
    {
        return false;
    }
    // What a version of somebody's code is called.
    if long == 40 && one.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return false;
    }
    let has = |is: fn(&char) -> bool| one.chars().any(|c| is(&c));
    let small = has(char::is_ascii_lowercase);
    let large = has(char::is_ascii_uppercase);
    let digit = has(char::is_ascii_digit);
    let sign = one
        .chars()
        .any(|c| c.is_ascii_punctuation() && !matches!(c, '-' | '_' | '.' | ',' | ':'));
    if small && large && digit && sign {
        return true;
    }
    if !(digit && (small || large)) || one.contains(['-', '_', '.', ',', ':']) {
        return false;
    }
    // How often a digit follows a letter or the other way round.
    let turns = one
        .as_bytes()
        .windows(2)
        .filter(|two| two[0].is_ascii_digit() != two[1].is_ascii_digit())
        .count();
    turns >= 4
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_looks_like_a_secret_is_one() {
        // Made for this test; none of them opens anything.
        for secret in [
            "hR7$kq!2Lm",
            "x9Kd83nQz71pWv",
            "4111 1111 1111 1111",
            concat!("gh", "p_", "0123456789abcdefghijABCDEFGHIJ012345"),
            concat!("export KEY=\"s", "k-", "made0up1for2this3test4only5\""),
            concat!(
                "eyJ",
                "hbGciOiJub25lIn0.",
                "eyJ",
                "zdWIiOiIxIn0.c2lnbmF0dXJl"
            ),
            concat!(
                "-----BEGIN ",
                "PRIVATE KEY-----\nMIIB\n-----END PRIVATE KEY-----"
            ),
            // Copied all day, and for ten minutes only.
            "1a59c90604da521dbda77f71b9f9e01c",
            "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
            "https://example.com/in?token=a8Kd03LmQ2",
            "https://example.com/reset?user=maya&code=482913",
            "https://example.com/reset?reset_token=550e8400-e29b-41d4-a716-446655440000",
            "https://example.com/back?code=4%2F0AbCdEf_made-up_ghIJk",
            "https://example.com/#access_token=mAdeUp1mAdeUp2&expires_in=3600",
            "https://example.com/app#/reset?password=correcthorse",
            "https://example.com/f.zip?X-Amz-Signature=0a1b2c3d4e5f60718293a4b5",
            concat!(
                "https://example.com/map?q=lisbon&x=AI",
                "zaMade0Up1Made2Up3Made4"
            ),
            "https://maya:made-up@example.com/",
        ] {
            assert_eq!(of(secret), Kind::Secret, "{secret}");
        }
    }

    #[test]
    fn what_people_copy_all_day_is_not() {
        for (text, kind) in [
            ("Two nights from 14 March, a quiet room", Kind::Text),
            ("+351 21 884 2000", Kind::Text),
            ("maya@example.com", Kind::Text),
            ("IMG_2024.JPG", Kind::Text),
            ("iPhone15Pro", Kind::Text),
            ("~/Documents/Lisbon/tickets.pdf", Kind::Text),
            ("Rua do Ouro 12, 1100-063 Lisboa", Kind::Text),
            ("2026-12-28", Kind::Text),
            ("https://example.com/a?b=c", Kind::Link),
            ("https://example.com/a?key=", Kind::Link),
            ("https://example.com/a?code=EN&token=", Kind::Link),
            ("https://example.com/a?code=SUMMER2025", Kind::Link),
            ("https://example.com/a?key=PROJ-1234", Kind::Link),
            ("https://example.com/a?key=annual-report-2025", Kind::Link),
            ("https://example.com/a?postal_code=1100063", Kind::Link),
            ("https://example.com/a?password=forgot", Kind::Link),
            ("https://example.com/a#how-to-reset-a-password", Kind::Link),
            ("f7ecb62ab6c01b4ae37370c44a4187e9f7c8358d", Kind::Text),
            ("550e8400-e29b-41d4-a716-446655440000", Kind::Text),
            ("#FF8800", Kind::Colour),
            ("rgb(255, 136, 0)", Kind::Colour),
            ("hsl(32deg 100% 50% / 80%)", Kind::Colour),
            ("#lisbon", Kind::Text),
            ("Item\tPrice\nBoots\t139\nSocks\t12", Kind::Table),
            ("fn main() {\n    let a = 1;\n    run(a);\n}", Kind::Code),
            ("useState(0);", Kind::Code),
            ("const a = f(1);", Kind::Code),
        ] {
            assert_eq!(of(text), kind, "{text}");
        }
    }

    #[test]
    fn colours_are_read_right() {
        let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.005);
        let orange = [1., 0.533, 0., 1.];
        assert!(near(colour("#f80").unwrap(), orange));
        assert!(near(colour("#FF8800").unwrap(), orange));
        assert!(near(colour("rgb(255,136,0)").unwrap(), orange));
        assert!(near(colour("hsl(32, 100%, 50%)").unwrap(), orange));
        assert!(colour("rgb(300,0,0)").is_none());
        assert!(colour("#12345").is_none());
    }
}
