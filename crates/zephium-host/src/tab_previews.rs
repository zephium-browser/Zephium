use zephium_app::home::{HomeCommand, PictureKey, Reply};
const HOME_PREFIX: &str = "/home/";

#[cfg(target_os = "windows")]
const ORIGIN: &str = "http://zephium-preview.localhost";
#[cfg(not(target_os = "windows"))]
const ORIGIN: &str = "zephium-preview://localhost";

/// Where the main frame reads a picture Home named.
pub(crate) fn home_picture_url(key: &PictureKey) -> String {
    format!(
        "{ORIGIN}{HOME_PREFIX}{}/{}/{}?v={}",
        key.profile, key.search, key.node, key.revision
    )
}

pub(crate) fn reading_url(search: &str, id: &str, index: u16) -> String {
    format!("{ORIGIN}/reading/{search}/{id}/{index}")
}

pub async fn home_picture(client: &crate::Client, key: PictureKey) -> Option<Vec<u8>> {
    if !client.current() || key.profile.to_string() != client.scope().profile_id {
        return None;
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    let done = Reply::new(move |bytes| {
        let _ = tx.send(bytes);
    });
    if !client
        .services
        .shell
        .dispatch(zephium_app::Command::Home(Box::new(
            HomeCommand::ReadPicture { key, done },
        )))
    {
        return None;
    }
    let bytes = tokio::time::timeout(std::time::Duration::from_secs(2), rx)
        .await
        .ok()?
        .ok()??;
    client.current().then_some(bytes)
}
