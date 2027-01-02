//! Makes what the app carries against questions about cookies from the two
//! lists as they are published: `cookie_rules UBLOCK EASYLIST OUT`.
use std::io::Write as _;
use zephium_blocker::{refusing_rules, CookieQuestions, EASYLIST_COOKIES, UBLOCK_COOKIES};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let given: Vec<_> = std::env::args_os().skip(1).collect();
    let [ublock, easylist, out] = &given[..] else {
        return Err("cookie_rules UBLOCK EASYLIST OUT".into());
    };
    let out = std::path::Path::new(out);
    std::fs::create_dir_all(out)?;
    let mut left = Vec::new();
    let mut report = String::new();
    for (id, path) in [(UBLOCK_COOKIES, ublock), (EASYLIST_COOKIES, easylist)] {
        let text = std::fs::read_to_string(path)?;
        let changed = text.lines().find(|l| l.starts_with("! Last modified:"));
        let changed = changed.ok_or("no date in the list")?;
        let all = refusing_rules(id, &text);
        report += &format!(
            "{id}\n  {}\n  {} taken over\n  {} left out: the list says they take more than needed\n  {} left out: they say yes, or it cannot be told\n  {} left out: they stop requests\n  {} left out: our own rules answer there\n  {} left out: they hide the way back to a site's own settings\n",
            changed.trim_start_matches("! "), all.kept, all.marked, all.accepting, all.requests, all.ours, all.reopening,
        );
        let file = std::fs::File::create(out.join(format!("{id}.txt.gz")))?;
        let mut zip = flate2::GzBuilder::new().write(file, flate2::Compression::best());
        zip.write_all(all.rules.as_bytes())?;
        zip.finish()?;
        left.push(all.rules);
    }
    let start = std::time::Instant::now();
    let made = CookieQuestions::compile(&left[0], &left[1])?;
    println!("compiled in {:?}", start.elapsed());
    println!("program {} bytes", made.program().len());
    println!("{:?}", made.hides().report());
    report += &format!(
        "{} taken over but not known here\n",
        made.skipped() + made.hides().report().rejected
    );
    std::fs::write(out.join("report.txt"), &report)?;
    print!("{report}");
    Ok(())
}
