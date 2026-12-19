//! Offline, including when a capture is incomplete.
use std::{io::Read, path::PathBuf};
use zephium_search::capture::{cases, replay_page, summary};
fn main() -> std::io::Result<()> {
    let dir = PathBuf::from(std::env::args_os().nth(1).expect("supply a check folder"));
    println!("Query\tExpected\tHistorical baseline\tAt capture\tAfter replay");
    let mut incomplete = false;
    for (i, (q, goal, before)) in cases().enumerate() {
        let mut bytes = Vec::new();
        let path = dir.join(format!("real-{}-results.json", i + 1));
        let result = std::fs::File::open(path)
            .and_then(|f| f.take(4 * 1024 * 1024 + 1).read_to_end(&mut bytes))
            .ok()
            .and_then(|_| replay_page(&bytes, q).ok());
        let Some((captured, s)) = result else {
            incomplete = true;
            println!("{q}\t{goal}\t{before}\t—\tMissing or unreadable");
            continue;
        };
        println!(
            "{q}\t{goal}\t{before}\t{}\t{}",
            captured.replace(char::is_control, " "),
            summary(&s)
        );
    }
    if incomplete {
        std::process::exit(1)
    }
    Ok(())
}
