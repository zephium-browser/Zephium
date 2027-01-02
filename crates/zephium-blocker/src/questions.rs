//! Questions about cookies: what keeps them out of sight and answers them with
//! a refusal. It is a policy of its own beside the ad and tracker lists, so it
//! holds when those are off, and can be off while they hold.
use std::sync::{Arc, OnceLock};

use zephium_core::blocker::{
    scriptlet_program_with_pauses, BlockerSite, ContentRuleDigest, DocumentStyleFailure,
    DocumentStylePlan, DocumentStyleProvider,
};

use crate::cosmetics::{CosmeticError, CosmeticPolicy};
use crate::scriptlets::{build_for, classify_for, question, Kind, Library, ScriptletRule};
use crate::{ScriptletTrust, Sha256};

const OWN: &str = include_str!("zephium_cookie_rules.txt");

/// The two lists as the app carries them, made by `examples/cookie_rules.rs`.
#[cfg(test)]
pub(crate) fn shipped_rules() -> Vec<String> {
    use std::io::Read as _;
    let read = |bytes: &[u8]| {
        let mut text = String::new();
        flate2::read::GzDecoder::new(bytes)
            .read_to_string(&mut text)
            .unwrap();
        text
    };
    let ublock = read(include_bytes!(
        "../../../assets/cookie-rules/v1/ublock-cookies.txt.gz"
    ));
    let easylist = read(include_bytes!(
        "../../../assets/cookie-rules/v1/easylist-cookies.txt.gz"
    ));
    [ublock, easylist]
        .iter()
        .flat_map(|text| text.lines().map(str::to_owned))
        .collect()
}

/// The rules against questions about cookies, ready for pages.
#[derive(Debug)]
pub struct CookieQuestions {
    hides: Arc<CosmeticPolicy>,
    program: Arc<str>,
    skipped: usize,
}

impl CookieQuestions {
    /// From the two lists as [`refusing_rules`](crate::refusing_rules) leaves
    /// them, and our own.
    pub fn compile(ublock: &str, easylist: &str) -> Result<Arc<Self>, CosmeticError> {
        let mut rules = Vec::new();
        let mut hides = String::new();
        let mut skipped = 0;
        for (text, trust) in [
            (ublock, ScriptletTrust::Trusted),
            (easylist, ScriptletTrust::Plain),
            (OWN, ScriptletTrust::Zephium),
        ] {
            for line in text.lines().filter(|line| !line.starts_with('!')) {
                match classify_for(Library::Answers, line) {
                    Kind::None => {
                        hides.push_str(line);
                        hides.push('\n');
                    }
                    Kind::Rule { unknown: false, .. } => rules.push(ScriptletRule {
                        line: line.to_owned(),
                        trust,
                    }),
                    Kind::Rule { .. } | Kind::Unsupported => skipped += 1,
                }
            }
        }
        rules.sort();
        rules.dedup();
        let program = build_for(Library::Answers, &rules)?;
        let mut script = program.map_or_else(String::new, |p| p.script.to_string());
        script.push_str(&question());
        Ok(Arc::new(Self {
            hides: CosmeticPolicy::compile_beside(&hides)?,
            program: script.into(),
            skipped,
        }))
    }

    /// Rules that name a scriptlet or a site in a form we do not have.
    pub fn skipped(&self) -> usize {
        self.skipped
    }

    /// What every page runs.
    pub fn program(&self) -> &str {
        &self.program
    }

    /// What is hidden.
    pub fn hides(&self) -> &CosmeticPolicy {
        &self.hides
    }

    /// `rules`, the styles of the ad and tracker lists if they are on, and
    /// these beside them, except on the sites in `left`, where the person
    /// wants to be asked.
    pub fn beside(
        self: &Arc<Self>,
        rules: Option<Arc<dyn DocumentStyleProvider>>,
        left: Arc<[BlockerSite]>,
    ) -> Arc<dyn DocumentStyleProvider> {
        Arc::new(Beside {
            rules,
            questions: self.clone(),
            left,
            script: OnceLock::new(),
        })
    }
}

#[derive(Debug)]
struct Beside {
    rules: Option<Arc<dyn DocumentStyleProvider>>,
    questions: Arc<CookieQuestions>,
    left: Arc<[BlockerSite]>,
    /// Both programs in one, made once for all views.
    script: OnceLock<Arc<str>>,
}

impl Beside {
    fn refuses(&self, url: &str) -> bool {
        BlockerSite::from_url(url).is_none_or(|site| !self.left.contains(&site))
    }
}

fn joined(first: &str, second: &str) -> Option<Arc<str>> {
    let all = |text| serde_json::from_str::<Vec<serde_json::Value>>(text).ok();
    let (mut first, second) = (all(first)?, all(second)?);
    first.extend(second);
    serde_json::to_string(&first).ok().map(Into::into)
}

impl DocumentStyleProvider for Beside {
    fn fingerprint(&self) -> ContentRuleDigest {
        let mut digest = Sha256::new();
        digest.update(b"zephium-cookie-questions-v1");
        for part in self
            .rules
            .iter()
            .map(|rules| rules.fingerprint())
            .chain([self.questions.hides.fingerprint()])
        {
            digest.update(part.as_bytes());
        }
        digest.update(Sha256::digest(self.questions.program.as_bytes()));
        for site in self.left.iter() {
            digest.update(site.as_str().as_bytes());
            digest.update([0]);
        }
        ContentRuleDigest::from_bytes(digest.finalize())
    }

    fn document_plan(&self, url: &str) -> Result<DocumentStylePlan, DocumentStyleFailure> {
        let rules = self.rules.as_ref().map(|rules| rules.document_plan(url));
        let rules = rules.transpose()?;
        if !self.refuses(url) {
            return Ok(rules.unwrap_or_else(DocumentStylePlan::empty));
        }
        let ours = self.questions.hides.document_plan(url)?;
        let Some(rules) = rules else {
            return Ok(ours);
        };
        let failed = || DocumentStyleFailure::Unavailable;
        let mut digest = Sha256::new();
        digest.update(rules.generic_digest.as_bytes());
        digest.update(ours.generic_digest.as_bytes());
        Ok(DocumentStylePlan {
            css: format!("{}{}", rules.css, ours.css).into(),
            generic: rules.generic || ours.generic,
            generic_digest: ContentRuleDigest::from_bytes(digest.finalize()),
            actions: joined(&rules.actions, &ours.actions).ok_or_else(failed)?,
            exceptions: joined(&rules.exceptions, &ours.exceptions).ok_or_else(failed)?,
        })
    }

    fn generic_selectors(
        &self,
        url: &str,
        tokens: &[String],
    ) -> Result<Vec<String>, DocumentStyleFailure> {
        let mut all = match &self.rules {
            Some(rules) => rules.generic_selectors(url, tokens)?,
            None => Vec::new(),
        };
        if self.refuses(url) {
            all.extend(self.questions.hides.generic_selectors(url, tokens)?);
            all.sort();
            all.dedup();
            all.truncate(2048);
        }
        Ok(all)
    }

    fn scriptlet_program(&self) -> Option<Arc<str>> {
        let script = self.script.get_or_init(|| {
            let rules = self.rules.as_ref().and_then(|r| r.scriptlet_program());
            let ours = scriptlet_program_with_pauses(&self.questions.program, self.left.iter());
            format!("{}{ours}", rules.as_deref().unwrap_or_default()).into()
        });
        Some(script.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scriptlet_calls;

    const UBLOCK: &str = "a.example##+js(trusted-click-element, #no)\na.example##.ask\n";
    const EASYLIST: &str = "##.cookie-ask\nb.example##+js(set-cookie, consent, denied)\nb.example##+js(trusted-set-cookie, consent, x)\n";

    #[test]
    fn a_list_reaches_only_what_it_is_trusted_with() {
        let all = CookieQuestions::compile(UBLOCK, EASYLIST).unwrap();
        let calls = scriptlet_calls(all.program());
        assert!(calls.contains(r##"zephiumTrustedClickElement("#no")"##));
        assert!(calls.contains(r#"zephiumSetCookie("consent", "denied")"#));
        assert!(!calls.contains("zephiumTrustedSetCookie"));
        // Ours answers the engine's own question; the rest is for any site.
        assert!(
            calls.contains(r##"zephiumRefuseCookies("#xe7COe:has(#L2AGLb)", "#xe7COe #W0wltc")"##)
        );
        assert!(all.program().contains("zephiumRefuseQuestion();"));
    }

    #[test]
    fn a_site_that_may_ask_gets_the_ad_rules_and_nothing_of_these() {
        let all = CookieQuestions::compile(UBLOCK, EASYLIST).unwrap();
        let ads: Arc<dyn DocumentStyleProvider> =
            CosmeticPolicy::compile_beside("a.example##.ad\n##.generic-ad\n").unwrap();
        let site = BlockerSite::from_url("https://a.example/").unwrap();
        let class = |name: &str| vec![format!(".{name}")];
        for (rules, has_ads) in [(Some(ads), true), (None, false)] {
            let both = all.beside(rules.clone(), [].into());
            let plan = both.document_plan("https://a.example/").unwrap();
            assert!(plan.css.contains(".ask"));
            assert_eq!(plan.css.contains(".ad"), has_ads);
            let found = |provider: &Arc<dyn DocumentStyleProvider>, name| {
                let found = provider.generic_selectors("https://a.example/", &class(name));
                !found.unwrap().is_empty()
            };
            assert!(found(&both, "cookie-ask"));
            assert_eq!(found(&both, "generic-ad"), has_ads);

            let left = all.beside(rules, [site.clone()].into());
            let plan = left.document_plan("https://a.example/").unwrap();
            assert!(!plan.css.contains(".ask"));
            assert_eq!(plan.css.contains(".ad"), has_ads);
            assert!(!found(&left, "cookie-ask"));
            assert_eq!(found(&left, "generic-ad"), has_ads);
            let other = left.document_plan("https://b.example/").unwrap();
            assert!(other.generic, "other sites are refused as before");
            assert!(left.scriptlet_program().unwrap().contains("a.example"));
            assert_ne!(both.fingerprint(), left.fingerprint());
        }
    }

    #[test]
    fn what_the_app_carries_is_ready_for_pages() {
        let text = shipped_rules().join("\n");
        let all = CookieQuestions::compile(&text, "").unwrap();
        // Rules for two forms of a name we do not have; the report names them.
        assert!(all.skipped() < 40, "{}", all.skipped());
        assert!(all.hides().report().accepted > 20_000);
        assert!(all.program().len() < 200_000);
    }
}
