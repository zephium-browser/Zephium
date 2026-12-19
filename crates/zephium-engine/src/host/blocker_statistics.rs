use super::*;
use zephium_core::blocker::BlockedLoadCounter;

impl EngineHost {
    pub(crate) fn blocked_on_site(
        &self,
        profile: ProfileId,
        site: &zephium_core::blocker::BlockerSite,
    ) -> Option<u64> {
        let mut total = None;
        for (id, view) in &self.views {
            if self
                .partitions
                .get(id)
                .is_some_and(|p| p.profile() == profile)
                && view.site_scope.counts_for(site)
            {
                #[cfg(target_os = "macos")]
                {
                    use wry::WebViewExtMacOS;
                    view.collect_content_block_counter(false);
                }
                total = Some(
                    view.site_scope
                        .collected()?
                        .saturating_add(total.unwrap_or(0)),
                );
            }
        }
        total
    }

    pub(crate) fn set_blocker_statistics(
        &mut self,
        profile: ProfileId,
        counter: BlockedLoadCounter,
    ) {
        if self.erasure_tombstones.contains(&profile)
            || self.blocker_statistics.len() >= zephium_core::session::MAX_SESSION_PROFILES
        {
            return;
        }
        self.blocker_statistics.entry(profile).or_insert(counter);
    }
    pub(crate) fn collect_blocker_statistics(&self, profile: ProfileId, reset: bool) {
        let Some(counter) = self.blocker_statistics.get(&profile) else {
            return;
        };
        counter.1.store(false, std::sync::atomic::Ordering::Relaxed);
        #[cfg(target_os = "macos")]
        {
            use wry::WebViewExtMacOS;
            for (id, view) in &self.views {
                if self
                    .partitions
                    .get(id)
                    .is_some_and(|p| p.profile() == profile)
                {
                    view.collect_content_block_counter(reset);
                }
            }
            if let Some(spare) = self
                .spare
                .as_ref()
                .filter(|s| s.partition.profile() == profile)
            {
                spare.view.collect_content_block_counter(reset);
            }
        }
        if reset {
            counter.0.store(0, std::sync::atomic::Ordering::Relaxed);
        }
    }
}
