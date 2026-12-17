//! Pictures of the nodes Home draws: its results page and the pages opened
//! from a search, as their tabs were last captured, and the picture each
//! place names for itself. Held in memory only, for as long as the search.

use std::collections::VecDeque;

use zephium_core::home::{HomeNode, SearchId, HOME_PICTURE_BUDGET_BYTES, MAX_HOME_PICTURE_BYTES};
use zephium_core::ids::ProfileId;

struct Picture {
    profile: ProfileId,
    search: SearchId,
    node: HomeNode,
    revision: u64,
    bytes: Box<[u8]>,
}

/// Oldest first.
#[derive(Default)]
pub(super) struct HomePictures {
    held: VecDeque<Picture>,
    revision: u64,
}

impl HomePictures {
    /// Keeps `bytes` as the picture of `node`, replacing the one it had; the
    /// profile's oldest pictures go until it is within its budget. Answers
    /// the new revision, or none when the picture is empty or too large.
    pub(super) fn keep(
        &mut self,
        profile: ProfileId,
        search: SearchId,
        node: HomeNode,
        bytes: Vec<u8>,
    ) -> Option<u64> {
        if bytes.is_empty() || bytes.len() > MAX_HOME_PICTURE_BYTES {
            return None;
        }
        self.held
            .retain(|held| held.profile != profile || held.search != search || held.node != node);
        let mut used: usize = self.used(profile);
        while used + bytes.len() > HOME_PICTURE_BUDGET_BYTES {
            let Some(at) = self.held.iter().position(|held| held.profile == profile) else {
                break;
            };
            if let Some(gone) = self.held.remove(at) {
                used -= gone.bytes.len();
            }
        }
        self.revision = self.revision.checked_add(1)?;
        let revision = match node {
            HomeNode::Destination(_) | HomeNode::DestinationCard(_) | HomeNode::PlaceCard(_) => {
                zephium_core::home::picture_revision(&bytes)
            }
            _ => self.revision,
        };
        self.held.push_back(Picture {
            profile,
            search,
            node,
            revision,
            bytes: bytes.into_boxed_slice(),
        });
        Some(revision)
    }

    fn used(&self, profile: ProfileId) -> usize {
        self.held
            .iter()
            .filter(|held| held.profile == profile)
            .map(|held| held.bytes.len())
            .sum()
    }

    pub(super) fn revision(&self, search: SearchId, node: HomeNode) -> Option<u64> {
        self.held
            .iter()
            .find(|held| held.search == search && held.node == node)
            .map(|held| held.revision)
    }

    pub(super) fn read(
        &self,
        profile: ProfileId,
        search: SearchId,
        node: HomeNode,
        revision: u64,
    ) -> Option<Vec<u8>> {
        self.held
            .iter()
            .find(|held| {
                held.profile == profile
                    && held.search == search
                    && held.node == node
                    && held.revision == revision
            })
            .map(|held| held.bytes.to_vec())
    }

    pub(super) fn forget_search(&mut self, search: SearchId) {
        self.held.retain(|held| held.search != search);
    }

    pub(super) fn forget_profile(&mut self, profile: ProfileId) {
        self.held.retain(|held| held.profile != profile);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(id: u128) -> ProfileId {
        ProfileId::from(id)
    }

    #[test]
    fn a_picture_at_its_bound_is_kept_and_one_past_it_or_empty_is_not() {
        let mut pictures = HomePictures::default();
        let (who, search) = (profile(1), SearchId(1));
        assert_eq!(
            pictures.keep(who, search, HomeNode::Results, Vec::new()),
            None
        );
        assert_eq!(
            pictures.keep(
                who,
                search,
                HomeNode::Results,
                vec![1; MAX_HOME_PICTURE_BYTES + 1]
            ),
            None
        );
        let revision = pictures
            .keep(
                who,
                search,
                HomeNode::Results,
                vec![1; MAX_HOME_PICTURE_BYTES],
            )
            .unwrap();
        assert_eq!(pictures.revision(search, HomeNode::Results), Some(revision));
        assert_eq!(
            pictures
                .read(who, search, HomeNode::Results, revision)
                .map(|bytes| bytes.len()),
            Some(MAX_HOME_PICTURE_BYTES)
        );
    }

    #[test]
    fn a_node_holds_one_picture_named_by_its_newest_revision() {
        let mut pictures = HomePictures::default();
        let (who, search) = (profile(1), SearchId(1));
        let first = pictures
            .keep(who, search, HomeNode::Place(0), vec![1])
            .unwrap();
        let second = pictures
            .keep(who, search, HomeNode::Place(0), vec![2])
            .unwrap();
        assert_ne!(first, second);
        assert_eq!(pictures.read(who, search, HomeNode::Place(0), first), None);
        assert_eq!(
            pictures.read(who, search, HomeNode::Place(0), second),
            Some(vec![2])
        );
        assert_eq!(
            pictures.read(profile(2), search, HomeNode::Place(0), second),
            None
        );
        assert_eq!(
            pictures.read(who, SearchId(2), HomeNode::Place(0), second),
            None
        );
        assert_eq!(pictures.held.len(), 1);
    }

    #[test]
    fn a_profile_keeps_its_budget_oldest_first_and_another_profile_is_untouched() {
        let mut pictures = HomePictures::default();
        let (who, other) = (profile(1), profile(2));
        let kept = pictures
            .keep(other, SearchId(999), HomeNode::Results, vec![9; 16])
            .unwrap();
        let fill = HOME_PICTURE_BUDGET_BYTES / MAX_HOME_PICTURE_BYTES;
        let mut revisions = Vec::new();
        for at in 0..fill {
            let search = SearchId(u64::try_from(at).unwrap() + 1);
            revisions.push(
                pictures
                    .keep(
                        who,
                        search,
                        HomeNode::Results,
                        vec![1; MAX_HOME_PICTURE_BYTES],
                    )
                    .unwrap(),
            );
        }
        assert_eq!(pictures.used(who), fill * MAX_HOME_PICTURE_BYTES);
        assert!(pictures.used(who) <= HOME_PICTURE_BUDGET_BYTES);
        let room = HOME_PICTURE_BUDGET_BYTES - pictures.used(who);
        pictures
            .keep(who, SearchId(500), HomeNode::Results, vec![1; room])
            .unwrap();
        assert_eq!(pictures.used(who), HOME_PICTURE_BUDGET_BYTES);
        assert_eq!(
            pictures.revision(SearchId(1), HomeNode::Results),
            Some(revisions[0]),
            "a profile exactly at its budget lets nothing go"
        );
        pictures
            .keep(who, SearchId(501), HomeNode::Results, vec![1])
            .unwrap();
        assert_eq!(pictures.revision(SearchId(1), HomeNode::Results), None);
        assert_eq!(
            pictures.revision(SearchId(2), HomeNode::Results),
            Some(revisions[1])
        );
        assert!(pictures.used(who) <= HOME_PICTURE_BUDGET_BYTES);
        assert_eq!(
            pictures.revision(SearchId(999), HomeNode::Results),
            Some(kept)
        );
    }

    #[test]
    fn a_search_or_a_profile_let_go_takes_its_pictures() {
        let mut pictures = HomePictures::default();
        let (who, other) = (profile(1), profile(2));
        pictures.keep(who, SearchId(1), HomeNode::Results, vec![1]);
        pictures.keep(who, SearchId(1), HomeNode::Place(1), vec![1]);
        pictures.keep(who, SearchId(2), HomeNode::Results, vec![1]);
        pictures.keep(other, SearchId(3), HomeNode::Results, vec![1]);
        pictures.forget_search(SearchId(1));
        assert_eq!(pictures.revision(SearchId(1), HomeNode::Results), None);
        assert_eq!(pictures.revision(SearchId(1), HomeNode::Place(1)), None);
        assert!(pictures.revision(SearchId(2), HomeNode::Results).is_some());
        pictures.forget_profile(who);
        assert_eq!(pictures.used(who), 0);
        assert!(pictures.revision(SearchId(3), HomeNode::Results).is_some());
    }
}
