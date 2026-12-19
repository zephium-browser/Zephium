//! Whether a site lets an anonymous reader take one path. A group naming the
//! reader wins over the common one; the longest matching rule decides.
use url::Url;

pub const MAX_ROBOTS_BYTES: usize = 128 * 1024;
const MAX_RULES: usize = 1024;

#[derive(Clone, Debug, Default)]
pub struct Robots(Vec<(bool, String)>);

impl Robots {
    pub fn parse(text: &str) -> Self {
        let (mut common, mut named) = (Vec::new(), None::<Vec<_>>);
        let (mut agents, mut rules_began) = (Vec::<String>::new(), false);
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or_default();
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim();
            let allow = match key.trim().to_ascii_lowercase().as_str() {
                "user-agent" => {
                    if std::mem::take(&mut rules_began) {
                        agents.clear();
                    }
                    agents.push(value.to_ascii_lowercase());
                    if agents.iter().any(|a| a == "zephium") {
                        named.get_or_insert_default();
                    }
                    continue;
                }
                "allow" => true,
                "disallow" => false,
                _ => continue,
            };
            rules_began = true;
            if value.is_empty() || value.len() > 2048 {
                continue;
            }
            let group = if agents.iter().any(|a| a == "zephium") {
                named.get_or_insert_default()
            } else if agents.iter().any(|a| a == "*") {
                &mut common
            } else {
                continue;
            };
            if group.len() < MAX_RULES {
                group.push((allow, value.to_owned()));
            }
        }
        Self(named.unwrap_or(common))
    }

    pub fn allows(&self, url: &Url) -> bool {
        let mut path = url.path().to_owned();
        if let Some(query) = url.query() {
            path.push('?');
            path.push_str(query);
        }
        self.0
            .iter()
            .filter(|(_, rule)| matches(rule, &path))
            .max_by_key(|(allow, rule)| (rule.len(), *allow))
            .is_none_or(|(allow, _)| *allow)
    }
}

/// `*` stands for any run and a closing `$` for the end.
fn matches(rule: &str, path: &str) -> bool {
    let (rule, whole) = rule.strip_suffix('$').map_or((rule, false), |r| (r, true));
    let mut parts = rule.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = path.strip_prefix(first) else {
        return false;
    };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else {
        return !whole || rest.is_empty();
    };
    for part in middle {
        let Some(at) = rest.find(part) else {
            return false;
        };
        rest = &rest[at + part.len()..];
    }
    if whole {
        rest.ends_with(last)
    } else {
        rest.contains(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_longest_rule_of_the_right_group_decides() {
        let robots = Robots::parse(
            "User-agent: other\nDisallow: /\n\nUser-agent: *\nDisallow: /private # no\nAllow: /private/open\nDisallow: /*.pdf$\nDisallow: /a*b/c\n",
        );
        let allows =
            |path: &str| robots.allows(&Url::parse(&format!("https://example.com{path}")).unwrap());
        assert!(allows("/") && allows("/private/open/x") && allows("/x.pdf?y"));
        assert!(!allows("/private/x") && !allows("/x.pdf") && !allows("/a1b/c"));
        let named = Robots::parse("User-agent: *\nDisallow: /\nUser-agent: Zephium\nDisallow: /x");
        assert!(named.allows(&Url::parse("https://example.com/y").unwrap()));
        assert!(Robots::parse("").allows(&Url::parse("https://example.com/").unwrap()));
    }
}
