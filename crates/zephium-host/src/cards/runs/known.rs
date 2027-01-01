//! What open sources know of the things a run puts on the canvas: how they
//! look, where they are, what the sky does there. Only names leave here.
use crate::cards::search::Search;
use std::{path::Path, sync::Arc};
use zephium_atlas::Atlas;
use zephium_known::{Ask, Known};
use zephium_product::workspace::blocks::{Got, Want};
use zephium_public_fetch::RouteSource;

/// The sources, with the answers they gave before. A private window has none.
pub(in crate::cards) fn of(
    profile: &Path,
    routes: RouteSource,
    private: bool,
) -> Option<Arc<Known>> {
    let folder = profile.join("known");
    (!private).then(|| Arc::new(Known::new(routes, Some(folder))))
}

pub(in crate::cards) fn atlas(
    profile: &Path,
    routes: RouteSource,
    private: bool,
) -> Option<Arc<Atlas>> {
    let folder = profile.join("maps");
    (!private).then(|| Arc::new(Atlas::new(routes, Some(folder))))
}

/// Asks for all of them at once, and answers in their order.
pub(super) async fn ask(known: &Known, search: Option<&Search>, wants: &[Want]) -> Vec<Got> {
    let mut here = zephium_search::Request::new("", zephium_search::Mode::Everything);
    here.system_languages();
    let things: Vec<_> = wants
        .iter()
        .filter_map(|want| match want {
            Want::Thing { name, kind, near } => Some(Ask {
                name,
                kind: *kind,
                near,
            }),
            Want::Weather { .. }
            | Want::Picture { .. }
            | Want::Money { .. }
            | Want::Shown { .. } => None,
        })
        .collect();
    let skies = wants.iter().map(|want| async move {
        match want {
            Want::Weather { place, from, to } => {
                let (from, to) = (from.parse().ok()?, to.parse().ok()?);
                known.weather(place, from, to).await
            }
            Want::Thing { .. } | Want::Picture { .. } | Want::Money { .. } | Want::Shown { .. } => {
                None
            }
        }
    });
    let looks = wants.iter().map(|want| async move {
        match want {
            Want::Picture { name } => search?.pictures_of(name).await.map(Got::Seen),
            Want::Shown { about, films } => search?.to_look_at(about, *films).await.map(Got::Shown),
            Want::Money { of } => {
                let (one, unit) = search?.worth(of).await?;
                Some(Got::Worth { one, unit })
            }
            Want::Thing { .. } | Want::Weather { .. } => None,
        }
    });
    let (things, skies, looks) = tokio::join!(
        known.things(&things, &here.language),
        futures_util::future::join_all(skies),
        futures_util::future::join_all(looks)
    );
    let mut things = things.into_iter();
    wants
        .iter()
        .zip(skies.into_iter().zip(looks))
        .map(|(want, (sky, look))| match want {
            Want::Thing { .. } => things.next().flatten().map(|t| Got::Thing(Box::new(t))),
            Want::Weather { .. } => sky.map(|w| Got::Weather(Box::new(w))),
            Want::Picture { .. } | Want::Money { .. } | Want::Shown { .. } => look,
        })
        .map(|got| got.unwrap_or(Got::Nothing))
        .collect()
}
