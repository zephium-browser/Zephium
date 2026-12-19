//! Inline address-field completion for the focused profile.
//!
//! The matching policy lives in `zephium_core::address_completion`; this module
//! gathers candidates from open tabs, the store reader (history, submitted
//! searches, bookmarks) and the curated popular fallback. Private sessions
//! never read or contribute personal candidates: they only see the offline
//! popular list, so nothing from a private tab can surface in a regular one.

use super::*;
use std::collections::HashMap;
use zephium_core::address_completion::{
    complete, AddressCompletion, Candidate, CompletionSource, POPULAR_SITES,
};
use zephium_core::ports::store::CompletionLookup;

use crate::api::AddressCompletionCompletion;

const MAX_COMPLETION_QUERY_BYTES: usize = 256;
const MAX_PENDING_COMPLETIONS: usize = 16;
const MAX_OPEN_TAB_CANDIDATES: usize = 80;

struct PendingAddressCompletion {
    profile: ProfileId,
    query: String,
    open_tabs: Vec<Candidate>,
    done: AddressCompletionCompletion,
}

#[derive(Default)]
pub(super) struct AddressCompletionState {
    pending: HashMap<u32, PendingAddressCompletion>,
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

fn popular_candidates() -> Vec<Candidate> {
    POPULAR_SITES
        .iter()
        .map(|host| Candidate::new(CompletionSource::Popular, format!("https://{host}")))
        .collect()
}

fn candidates(open_tabs: Vec<Candidate>, lookup: CompletionLookup) -> Vec<Candidate> {
    let mut all = open_tabs;
    for (rank, hit) in lookup.history.into_iter().enumerate() {
        all.push(
            Candidate::new(CompletionSource::History, hit.value)
                .counted(hit.count, hit.last_used)
                .ranked(rank as u32),
        );
    }
    for (rank, hit) in lookup.bookmarks.into_iter().enumerate() {
        all.push(
            Candidate::new(CompletionSource::Bookmark, hit.value)
                .counted(hit.count, hit.last_used)
                .ranked(rank as u32),
        );
    }
    for (rank, hit) in lookup.searches.into_iter().enumerate() {
        all.push(
            Candidate::new(CompletionSource::SearchQuery, hit.value)
                .counted(hit.count, hit.last_used)
                .ranked(rank as u32),
        );
    }
    all.extend(popular_candidates());
    all
}

impl Shell {
    /// Open web tabs of every space belonging to `profile`, in sidebar order.
    /// Only the profile's own spaces contribute, so another profile's tabs can
    /// never suggest an address here.
    fn completion_open_tabs(&self, profile: ProfileId) -> Vec<Candidate> {
        let mut tabs = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for space in self.spaces.iter().filter(|space| space.profile == profile) {
            let ids = self
                .placement_tabs(Placement::Favorites { space: space.id })
                .into_iter()
                .chain(self.placement_tabs(Placement::Space {
                    space: space.id,
                    section: SpaceSection::Pinned,
                }))
                .chain(self.placement_tabs(Placement::Space {
                    space: space.id,
                    section: SpaceSection::Today,
                }));
            for id in ids {
                if tabs.len() >= MAX_OPEN_TAB_CANDIDATES {
                    break;
                }
                let Some(url) = self
                    .items
                    .tab(id)
                    .and_then(|tab| tab.url.as_ref())
                    .filter(|url| {
                        matches!(url.scheme(), "http" | "https")
                            && zephium_core::navigation::is_allowed(url)
                    })
                else {
                    continue;
                };
                let url = url.to_string();
                if !seen.insert(url.clone()) {
                    continue;
                }
                let rank = tabs.len() as u32;
                tabs.push(Candidate::new(CompletionSource::OpenTab, url).ranked(rank));
            }
        }
        tabs
    }

    pub(super) fn address_complete(
        &mut self,
        request_id: u32,
        query: String,
        done: AddressCompletionCompletion,
    ) {
        if !self.search.autocomplete
            || query.is_empty()
            || query.len() > MAX_COMPLETION_QUERY_BYTES
            || query.trim() != query
        {
            done.finish(None);
            return;
        }
        let Some(window) = self.windows.focused() else {
            done.finish(None);
            return;
        };
        let profile = window.profile;
        let now = now_secs();
        let private = self.private_shown()
            || self.profiles.get(profile).is_some_and(|profile| {
                profile.kind == zephium_core::profiles::ProfileKind::Incognito
            });
        if private {
            // No personal candidates in a private session; the curated
            // offline list keeps typing pleasant without touching history.
            let completion = complete(&query, &popular_candidates(), now);
            done.finish(completion);
            return;
        }
        let open_tabs = self.completion_open_tabs(profile);
        if let Some(reads) = &self.store_reads {
            if self.address_completions.pending.len() >= MAX_PENDING_COMPLETIONS
                || !reads.request_completion(request_id, profile, query.clone())
            {
                done.finish(None);
                return;
            }
            if let Some(replaced) = self.address_completions.pending.insert(
                request_id,
                PendingAddressCompletion {
                    profile,
                    query,
                    open_tabs,
                    done,
                },
            ) {
                replaced.done.finish(None);
            }
            return;
        }
        let lookup = crate::store_reads::read_completion(
            &*self.store,
            profile,
            &query,
            crate::store_reads::COMPLETION_READ_LIMIT,
        );
        let completion = complete(&query, &candidates(open_tabs, lookup), now);
        done.finish(completion);
    }

    pub(super) fn on_completion_read(
        &mut self,
        request_id: u32,
        profile: ProfileId,
        query: String,
        lookup: CompletionLookup,
    ) {
        let Some(pending) = self.address_completions.pending.remove(&request_id) else {
            return;
        };
        let current = pending.profile == profile
            && pending.query == query
            && self.search.autocomplete
            && !self.private_shown()
            && self
                .windows
                .focused()
                .is_some_and(|window| window.profile == profile)
            && self.profiles.get(profile).is_none_or(|profile| {
                profile.kind != zephium_core::profiles::ProfileKind::Incognito
            });
        if !current {
            pending.done.finish(None);
            return;
        }
        let completion: Option<AddressCompletion> =
            complete(&query, &candidates(pending.open_tabs, lookup), now_secs());
        pending.done.finish(completion);
    }

    /// Answers every waiting completion request; used when the shell shuts
    /// down so the desktop command never holds a dead channel.
    pub(super) fn fail_pending_address_completions(&mut self) {
        for (_, pending) in self.address_completions.pending.drain() {
            pending.done.finish(None);
        }
    }
}
