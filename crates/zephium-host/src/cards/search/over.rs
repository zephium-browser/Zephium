//! What the launcher asks for, which lies over other apps: no window of
//! Zephium is in front then, so none of them can be the one that asks. The
//! person's settings decide the same as in the field.
use super::*;
use zephium_core::preferences::Preference;
use zephium_search::InstantAnswer;

impl Search {
    /// Phrases that go on from the words. Drop the future on every letter.
    pub async fn phrases(&self, words: &str) -> Vec<String> {
        let allowed = || {
            !self.private
                && self.ready.load(Ordering::Acquire)
                && self
                    .settings
                    .borrow()
                    .value
                    .enabled(Preference::Suggestions)
        };
        if !allowed() || !remote_query_allowed(words) {
            return Vec::new();
        }
        let engine = self.settings.borrow().value.search_engine();
        let Some(url) = engine.suggestions(words) else {
            return Vec::new();
        };
        tokio::time::sleep(Duration::from_millis(180)).await;
        if !allowed() {
            return Vec::new();
        }
        let Ok(bytes) = self.completions(url).await else {
            return Vec::new();
        };
        WebSuggestions::parse(self.partition.profile(), words, &bytes)
            .map(|web| web.phrases().to_vec())
            .unwrap_or_default()
    }

    /// An amount of money in another currency, by the table of the day.
    pub async fn exchanged(&self, words: &str) -> Option<InstantAnswer> {
        if !zephium_search::currency_query(words) {
            return None;
        }
        let wait = Duration::from_secs(4);
        tokio::time::timeout(wait, self.currency(|| true, words))
            .await
            .ok()?
    }
}
