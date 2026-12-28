//! Words a person chose to answer with, put into the page's own field. Nothing
//! is pressed there: they read it where it stands and send it themselves.
use super::*;
use crate::door::plan;
use page_reader::{PageFieldKind, PagePassage, PageRole};
use zephium_page_assist::{
    actions::Verb,
    steps::{StepEffect, StepRequest},
};

/// How long a page may take until it has a field to write into.
const PATIENCE: Duration = Duration::from_secs(20);
const AGAIN: Duration = Duration::from_millis(400);

/// What people write into where they answer somebody.
const NAMES: [&str; 14] = [
    "comment",
    "reply",
    "answer",
    "message",
    "respond",
    "markdown",
    "review",
    "kommentar",
    "antwort",
    "nachricht",
    "commentaire",
    "réponse",
    "mensaje",
    "odpowied",
];

/// The one field an answer goes into. Where that is a guess, there is none.
fn field_for(passages: &[PagePassage]) -> Option<&PagePassage> {
    let all: Vec<&PagePassage> = passages
        .iter()
        .filter(|p| p.role == PageRole::Field(PageFieldKind::Text))
        .collect();
    let named = |p: &&&PagePassage| {
        let name = p.text.to_lowercase();
        NAMES.iter().any(|n| name.contains(n))
    };
    // The field under everything that was said is the one for the next answer.
    let own = all.iter().filter(named).rfind(|p| p.region < 2);
    own.copied().or(match all[..] {
        [one] if one.region == 0 => Some(one),
        _ => None,
    })
}

impl Runs {
    /// Waits for the page on this card and writes the words into it. A field
    /// that already holds something of theirs is left as it is.
    pub(super) async fn answer_on(&self, card: CardId, url: &str, words: &str) -> Result<()> {
        if !browser::safe(words)
            || words.len() > zephium_agentic::MAX_SEMANTIC_ACTION_TEXT_BYTES
            || !self.allowed_site(url)
        {
            return Err(Error::Invalid);
        }
        let end = Instant::now() + PATIENCE;
        loop {
            match self.write_once(card, url, words).await {
                Err(Error::Missing) if Instant::now() < end => tokio::time::sleep(AGAIN).await,
                settled => return settled,
            }
        }
    }

    /// `Missing` while there may still be a field.
    async fn write_once(&self, card: CardId, url: &str, words: &str) -> Result<()> {
        let page = self
            .visible
            .page(self.scope, card, None)
            .filter(|p| page_reader::matches_document(p.item, p.epoch, url))
            .ok_or(Error::Missing)?;
        let read = self.observe(page).await.map_err(|_| Error::Missing)?;
        let field = field_for(&read.passages).ok_or(Error::Missing)?;
        if field.value.as_ref().is_some_and(|v| !v.trim().is_empty()) {
            return Err(Error::Stale);
        }
        let step = StepRequest {
            verb: Verb::Fill,
            read: read.read,
            target: Some(field.id),
            direction: None,
            value: Some(words.to_owned()),
        };
        let (plan, _) = plan(page.anonymous, page.item, page.epoch, &step)?;
        if plan.resolved.effect != StepEffect::Draft {
            return Err(Error::Invalid);
        }
        let planned = page_reader::planned_read(page.item, step.read).ok_or(Error::Missing)?;
        let actions = self.jobs.actions.get().ok_or(Error::Unavailable)?;
        actions
            .person(
                self.scope,
                card,
                page,
                url.to_owned(),
                &planned,
                plan.proposal,
            )
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(id: u16, text: &str, region: u8) -> PagePassage {
        PagePassage {
            id,
            role: PageRole::Field(PageFieldKind::Text),
            text: text.into(),
            verbatim: false,
            value: None,
            region,
            href: None,
        }
    }

    #[test]
    fn an_answer_goes_into_the_last_field_made_for_one_or_into_none() {
        let id = |list: &[PagePassage]| field_for(list).map(|p| p.id);
        let search = |id| PagePassage {
            role: PageRole::Field(PageFieldKind::Search),
            ..field(id, "Search comments", 2)
        };
        let page = [
            search(1),
            field(2, "Filter labels", 1),
            field(3, "Reply to this review", 0),
            field(4, "Add a comment", 0),
        ];
        assert_eq!(id(&page), Some(4));
        assert_eq!(id(&page[..2]), None);
        assert_eq!(id(&[search(1), field(2, "Text", 0)]), Some(2));
        assert_eq!(id(&[field(1, "Name", 0), field(2, "City", 0)]), None);
        let secret = PagePassage {
            role: PageRole::Field(PageFieldKind::Password),
            ..field(1, "Answer", 0)
        };
        assert_eq!(id(&[secret]), None);
    }
}
