//! What they kept, what they fetched and where the hours went.

use super::{clock, draw, words, Dice, Size};
use crate::cards::Profile;
use crate::door::Product;
use anyhow::{anyhow, Result};
use std::path::Path;
use zephium_core::{
    bookmarks::{BookmarkReply, BookmarkRequest, KeptChange},
    downloads::{
        DownloadRecord, DownloadState, DownloadStoreCall, DownloadStoreReply, FileIdentity,
    },
    ids::DownloadId,
    ports::store::Store as _,
    product::WorkspaceId,
    time::{HourTally, Place, Tally, HOUR_MS},
};

const DAY: i64 = 86_400_000;

/// Eight collections, each from what one subject left behind.
const COLLECTIONS: [(&str, usize, &[&str]); 8] = [
    (
        "Films worth another look",
        0,
        &["One window, and nothing else"],
    ),
    ("Cameras and sound", 5, &[]),
    (
        "Flat hunting",
        1,
        &["Ask about the boiler", "The one with the balcony"],
    ),
    ("Japan", 3, &["Book by the middle of January"]),
    ("Farbe", 4, &[]),
    ("Rust and export", 2, &["The thread that found it"]),
    ("Money and papers", 7, &[]),
    ("Home and garden", 8, &["For the spring"]),
];

fn kept(profile: &Profile, request: BookmarkRequest) -> Result<i64> {
    match profile.store.bookmarks(profile.id(), request) {
        BookmarkReply::Added(id) => Ok(id),
        BookmarkReply::Done => Ok(0),
        BookmarkReply::Failed(e) => Err(anyhow!("bookmarks: {e:?}")),
        _ => Err(anyhow!("an unknown bookmark answer")),
    }
}

/// Some 80 bookmarks, saved over the days of the life.
fn bookmarks(profile: &Profile, size: Size, dice: &mut Dice) -> Result<()> {
    let (each, days) = match size {
        Size::Day => (2, 1),
        Size::Week => (5, 7),
        Size::Month => (10, 30),
        Size::Year => (40, 365),
    };
    for (n, (name, subject, whys)) in COLLECTIONS.into_iter().enumerate() {
        clock::set(clock::end() - i64::from(days) * DAY + n as i64 * 60_000);
        let folder = BookmarkRequest::AddFolder {
            parent: None,
            title: name.into(),
        };
        let folder = kept(profile, folder)?;
        let own = words::SUBJECTS[subject].pages.lines();
        // The places they go every day, each at most once to a collection.
        let daily = words::DAILY.lines().filter(|line| !line.trim().is_empty());
        let count = daily.clone().count();
        let daily = daily.cycle().skip(n * 3).take(count);
        let pages = own
            .chain(daily)
            .filter_map(|line| line.trim().split_once('|'));
        for (i, (url, title)) in pages.take(each).enumerate() {
            let ago = (dice.below(days as usize) as i64) * DAY;
            clock::set(clock::end() - ago - 3_600_000 + i as i64 * 1000);
            let url = format!("https://{url}");
            let link = BookmarkRequest::AddLink {
                parent: Some(folder),
                title: title.into(),
                url,
                if_absent: false,
            };
            let id = kept(profile, link)?;
            if let Some(why) = whys.get(i) {
                let change = KeptChange::Why((*why).into());
                kept(profile, BookmarkRequest::Keep { id, change })?;
            }
            // Most pages name a picture of their own.
            if dice.below(10) < 7 {
                let change = KeptChange::Picture {
                    at: (clock::end() - ago) / 1000,
                    picture: Some(draw::page(dice)),
                };
                kept(profile, BookmarkRequest::Keep { id, change })?;
            }
        }
    }
    Ok(())
}

/// Name, where from, bytes and days ago.
pub const FETCHED: [(&str, &str, u64, u32); 18] = [
    (
        "Halina-interview-card-2.wav",
        "https://drive.google.com",
        1_284_000_000,
        0,
    ),
    (
        "lease-draft-zablocie.pdf",
        "https://mail.google.com",
        412_000,
        0,
    ),
    ("faktura-2026-12-0412.pdf", "https://allegro.pl", 88_000, 1),
    (
        "tidepool-crash-long-clip.log",
        "https://github.com",
        2_310_000,
        2,
    ),
    (
        "JR-single-tickets-vs-pass.xlsx",
        "https://docs.google.com",
        41_000,
        4,
    ),
    (
        "Fraunces-variable.zip",
        "https://fonts.google.com",
        1_920_000,
        5,
    ),
    (
        "kiln-room-ambience-long-take.flac",
        "https://freesound.org",
        236_000_000,
        6,
    ),
    (
        "DaVinci_Resolve_20.1_Mac.zip",
        "https://www.blackmagicdesign.com",
        3_120_000_000,
        8,
    ),
    (
        "Farbkorrektur-Lektion-5-Hauttoene-Uebungsmaterial.zip",
        "https://vimeo.com",
        640_000_000,
        9,
    ),
    (
        "rozklad-jazdy-tramwaje-zima.pdf",
        "https://mpk.krakow.pl",
        1_100_000,
        11,
    ),
    (
        "pit-2026-wzor.pdf",
        "https://www.podatki.gov.pl",
        730_000,
        13,
    ),
    (
        "京都の町家に泊まる.pdf",
        "https://www.japan.travel",
        3_400_000,
        14,
    ),
    (
        "A7C-II_help_guide_EN.pdf",
        "https://helpguide.sony.net",
        24_000_000,
        15,
    ),
    ("balcony-plan.png", "https://www.figma.com", 910_000, 8),
    (
        "running-plan-6-weeks.ics",
        "https://calendar.google.com",
        6_000,
        10,
    ),
    (
        "noborizaka-firing-reference.mp4",
        "https://vimeo.com",
        412_000_000,
        19,
    ),
    (
        "studio-release-form.docx",
        "https://docs.google.com",
        52_000,
        22,
    ),
    (
        "old-workshop-photos-scans.zip",
        "https://drive.google.com",
        188_000_000,
        12,
    ),
];

fn downloads(profile: &Profile, size: Size) -> Result<()> {
    let session = DownloadId::generate();
    let folder = Path::new(&std::env::temp_dir()).join("made-up-downloads");
    for (n, (name, source, bytes, ago)) in FETCHED.into_iter().enumerate() {
        if ago >= size.days() {
            continue;
        }
        let at = clock::end() - i64::from(ago) * DAY - 1_800_000 - n as i64 * 60_000;
        clock::set(at);
        // The newest is stopped half way, one older one never came.
        let state = match n {
            0 => DownloadState::Paused,
            7 => DownloadState::Failed,
            _ => DownloadState::Completed,
        };
        let done = state == DownloadState::Completed;
        let record = DownloadRecord {
            id: DownloadId::generate(),
            session,
            revision: 1,
            created_at: at / 1000,
            filename: name.into(),
            source: source.into(),
            restart: None,
            source_is_context: false,
            state,
            received: if done { bytes } else { bytes / 3 },
            total: Some(bytes),
            error: None,
            destination: done.then(|| folder.join(name)),
            staging: None,
            staging_identity: None,
            identity: done.then_some(FileIdentity {
                volume: 1,
                file: n as u64 + 1,
                file_high: 0,
                bytes,
                modified: None,
            }),
            writer: None,
            writer_released: true,
            insecure: false,
        };
        let (tell, told) = std::sync::mpsc::channel();
        let call = DownloadStoreCall::Save(Box::new(record));
        let taken = profile.store.download_call(
            profile.id(),
            call,
            Box::new(move |reply| {
                let _ = tell.send(matches!(reply, DownloadStoreReply::Error(_)));
            }),
        );
        anyhow::ensure!(taken && !told.recv()?, "download {name} was not kept");
    }
    Ok(())
}

const SITES: [&str; 8] = [
    "youtube.com",
    "google.com",
    "github.com",
    "vimeo.com",
    "allegro.pl",
    "wikipedia.org",
    "reddit.com",
    "figma.com",
];

/// Where the hours of each day went, by the workspace they were in.
async fn hours(
    product: &Product,
    size: Size,
    workspaces: &[WorkspaceId],
    dice: &mut Dice,
) -> Result<()> {
    if workspaces.is_empty() {
        return Ok(());
    }
    clock::set(clock::end());
    let now = jiff::Zoned::now();
    let local = now.timestamp().as_millisecond() + i64::from(now.offset().seconds()) * 1000;
    let today = local.div_euclid(DAY) * 24;
    let mut by = std::collections::BTreeMap::<usize, Vec<HourTally>>::new();
    for ago in 0..i64::from(size.days().min(60)) {
        let weekend =
            (today / 24 - ago).rem_euclid(7) == 2 || (today / 24 - ago).rem_euclid(7) == 3;
        let last = if ago == 0 {
            10
        } else if weekend {
            14
        } else {
            19
        };
        for hour in 8..=last {
            let w = dice
                .below(workspaces.len())
                .min(dice.below(workspaces.len()));
            let at = today - ago * 24 + hour;
            let mut spent = |place, ms: i64| {
                by.entry(w).or_default().push(HourTally {
                    hour: at,
                    place,
                    tally: Tally {
                        spent_ms: ms,
                        opens: 1 + dice.below(5) as u32,
                    },
                });
            };
            let minute = HOUR_MS / 60;
            let site = SITES[(hour as usize + ago as usize * 3) % SITES.len()];
            spent(
                Place::Site(site.into()),
                minute * (6 + (ago * 7 + hour) % 24),
            );
            spent(Place::Work, minute * (4 + (ago * 5 + hour * 3) % 26));
        }
    }
    for (w, tallies) in by {
        product
            .lived(workspaces[w], tallies)
            .await
            .map_err(|e| anyhow!("hours: {e:?}"))?;
    }
    Ok(())
}

pub(super) async fn fill(
    profile: &Profile,
    product: &Product,
    size: Size,
    workspaces: &[WorkspaceId],
) -> Result<()> {
    let dice = &mut Dice::new(0x5348_454C);
    bookmarks(profile, size, dice)?;
    downloads(profile, size)?;
    hours(product, size, workspaces, dice).await?;
    clock::set(clock::end());
    Ok(())
}
