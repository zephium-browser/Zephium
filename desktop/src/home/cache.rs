use super::*;
use zephium_map::session::{Expect, Failure, FetchResult};
use zephium_map_driver::{FetchRequest, Fetcher, Reading};

pub(super) struct Rules {
    pub(super) public: Arc<PublicIo>,
    pub(super) memo: Arc<ProfileMemo>,
}

impl Fetcher for Rules {
    fn fetch(&self, request: FetchRequest) -> Reading<Result<FetchResult, Failure>> {
        if request.expect != Expect::Text
            || request.url.path() != "/robots.txt"
            || request.url.query().is_some()
            || !zephium_public_fetch::guard::public_target(&request.url)
        {
            return self.public.fetch(request);
        }
        let public = self.public.clone();
        let memo = self.memo.clone();
        Box::pin(async move {
            let url = request.url.clone();
            let origin = url.origin().ascii_serialization();
            let read_memo = memo.clone();
            let key = origin.clone();
            if let Some(bytes) = tokio::task::spawn_blocking(move || {
                read_memo.store.map_robots(read_memo.profile, key)
            })
            .await
            .ok()
            .flatten()
            .map(|(_, bytes)| bytes)
            .filter(|bytes| bytes.len() <= request.max_bytes as usize)
            {
                return Ok(FetchResult {
                    final_url: url,
                    content_type: "text/plain".into(),
                    charset: None,
                    bytes,
                    truncated: false,
                });
            }
            let read = public.fetch(request).await?;
            if read.final_url == url
                && !read.truncated
                && read.bytes.len() <= 65536
                && !read.bytes.windows(3).any(|w| w == b"://")
            {
                let bytes = read.bytes.clone();
                tokio::task::spawn_blocking(move || {
                    memo.while_current(|| memo.store.save_map_robots(memo.profile, origin, bytes))
                })
                .await
                .ok();
            }
            Ok(read)
        })
    }
}
