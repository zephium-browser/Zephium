//! A month is written once for each size and each version of what makes it,
//! into the build folder; after that a copy of it is opened.

use super::{clock, write::write, Size};
use crate::cards::Profile;
use crate::profile::ProfileDirectory;
use anyhow::{Context as _, Result};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::{Path, PathBuf};

/// Everything the month is made from. A change to any of them writes it anew.
const MADE_FROM: [&str; 10] = [
    include_str!("shelves.rs"),
    include_str!("coding.rs"),
    include_str!("asked.rs"),
    include_str!("mod.rs"),
    include_str!("words.rs"),
    include_str!("write.rs"),
    include_str!("draw.rs"),
    include_str!("clock.rs"),
    include_str!("../../../zephium-store/src/migrations.rs"),
    include_str!("../../../zephium-store/src/product_schema.rs"),
];

fn shelf(size: Size) -> Result<PathBuf> {
    let program = std::env::current_exe()?;
    let target = program
        .ancestors()
        .find(|folder| folder.join("CACHEDIR.TAG").is_file())
        .context("no build folder")?;
    let mut made = DefaultHasher::new();
    MADE_FROM.hash(&mut made);
    // Where the clock cannot be moved the month ends today.
    (clock::end() / 86_400_000).hash(&mut made);
    let name = format!("{size:?}-{:016x}", made.finish()).to_lowercase();
    Ok(target.join("life").join(name))
}

fn copy(from: &Path, to: &Path) -> Result<()> {
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let there = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            if !there.exists() {
                ProfileDirectory::private(there.clone()).map_err(anyhow::Error::msg)?;
            }
            copy(&entry.path(), &there)?;
        } else if entry.file_type()?.is_file() {
            // A copy keeps the file's time, which is what a note goes by.
            std::fs::copy(entry.path(), there)?;
        }
    }
    Ok(())
}

async fn make(size: Size, shelf: &Path) -> Result<()> {
    let began = std::time::Instant::now();
    let (directory, temporary) = ProfileDirectory::throwaway()?;
    clock::set(clock::end() - i64::from(size.days()) * 86_400_000);
    let profile = Profile::prepare(directory).await?;
    write(&profile, size, &temporary.path().join("notes")).await?;
    anyhow::ensure!(profile.close().await, "the month was not saved");
    let shelves = shelf.parent().context("no shelf")?;
    std::fs::create_dir_all(shelves)?;
    // Whole or not at all: two runs may get here together.
    let half = shelves.join(format!(".{}", std::process::id()));
    ProfileDirectory::private(half.clone()).map_err(anyhow::Error::msg)?;
    copy(temporary.path(), &half)?;
    if std::fs::rename(&half, shelf).is_err() {
        std::fs::remove_dir_all(&half)?;
    }
    println!("life written in {:?}", began.elapsed());
    Ok(())
}

/// Puts the month into the folder of a profile that is thrown away, before it
/// is opened, and leaves the clock at its end.
pub async fn furnish(size: Size, into: &ProfileDirectory) -> Result<()> {
    anyhow::ensure!(into.temporary, "a throwaway only");
    let shelf = shelf(size)?;
    if !shelf.is_dir() {
        make(size, &shelf).await?;
    }
    copy(&shelf, &into.path)?;
    clock::set(clock::end() + clock::after());
    Ok(())
}
