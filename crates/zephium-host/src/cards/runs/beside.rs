//! What the agent does to the page in front of them: looks at how it is laid
//! out, puts a look on its site, and marks words in it.

use super::*;
use page_reader::{PageOutline, Rgb};

const PATIENCE: Duration = Duration::from_secs(5);

fn design(outline: &PageOutline) -> String {
    let hex = |c: Rgb| format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2);
    let nodes: Vec<_> = outline
        .nodes
        .iter()
        .map(|node| {
            serde_json::json!({
                "selector": node.selector,
                "kind": format!("{:?}", node.kind).to_lowercase(),
                "count": node.count,
                "background": node.background.map(hex),
                "color": node.color.map(hex),
                "size": node.font_size_px,
            })
        })
        .collect();
    serde_json::json!({
        "dark": outline.dark,
        "background": outline.background.map(hex),
        "text": outline.text.map(hex),
        "link": outline.link.map(hex),
        "accent": outline.accent.map(hex),
        "fonts": outline.fonts,
        "pieces": nodes,
    })
    .to_string()
}

impl Host {
    /// The document of the page they look at, where it may be worked with.
    fn in_front(&self, key: Key, card: CardId) -> Result<Page> {
        self.runs.check(key)?;
        let page = self.runs.visible.page(key.scope(), card, None);
        page.filter(|page| page_reader::readable(page.item))
            .ok_or(Error::Missing)
    }

    pub(super) async fn design_of(&self, key: Key, card: CardId) -> Result<String> {
        let page = self.in_front(key, card)?;
        let (send, recv) = oneshot::channel();
        self.runs
            .engine
            .page_outline(page.item, page.epoch, move |outline| {
                let _ = send.send(outline);
            });
        match tokio::time::timeout(PATIENCE, recv).await {
            Ok(Ok(Ok(outline))) => Ok(design(&outline)),
            _ => Err(Error::Unavailable),
        }
    }

    /// Refused in words, so that what was written can be mended.
    pub(super) async fn restyle_front(
        &self,
        key: Key,
        card: CardId,
        name: String,
        css: String,
    ) -> Result<w::hands::Receipt> {
        self.in_front(key, card)?;
        let hands = self.runs.hands.clone().ok_or(Error::Unavailable)?;
        let (url, _) = hands.address(key, card).await?;
        Ok(hands.wear(key, url, name, css).await)
    }

    pub(super) async fn mark_front(
        &self,
        key: Key,
        card: CardId,
        quotes: Vec<String>,
    ) -> Result<Vec<u8>> {
        let page = self.in_front(key, card)?;
        let (send, recv) = oneshot::channel();
        self.runs
            .engine
            .page_mark_quotes(page.item, page.epoch, quotes, move |found| {
                let _ = send.send(found);
            });
        tokio::time::timeout(PATIENCE, recv)
            .await
            .ok()
            .and_then(|found| found.ok())
            .ok_or(Error::Unavailable)
    }
}
