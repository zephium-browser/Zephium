//! Settings, every group of them.

use super::*;
use crate::shell::places::SettingsGroup as Group;

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    shots
        .bench
        .update(|s, _, cx| s.set_travel(Duration::ZERO, cx))?;
    for (name, group) in [
        ("general", Group::General),
        ("account", Group::Account),
        ("look", Group::Look),
        ("passwords", Group::Passwords),
        ("search", Group::Search),
        ("privacy", Group::Privacy),
        ("agent", Group::Agent),
        ("connections", Group::Connections),
        ("extensions", Group::Extensions),
        ("keys", Group::Keys),
        ("about", Group::About),
    ] {
        shots.bench.update(|s, _, cx| s.show_settings(group, cx))?;
        shots.rest()?;
        // Nothing downloads here, and that says so.
        shots.bench.update(|s, _, cx| s.unsay(cx))?;
        shots.take(name)?;
    }
    for (name, words) in [
        ("find-sleep", "sleep"),
        ("find-many", "history"),
        ("find-none", "sandwich"),
    ] {
        shots
            .bench
            .update(|s, w, cx| s.find_setting(words, w, cx))?;
        shots.take(name)?;
    }
    shots.bench.update(|s, w, cx| {
        s.find_setting("", w, cx);
        s.show_settings(Group::Keys, cx);
        s.change_keys("tab.new", w, cx);
    })?;
    shots.take("keys-listening")?;
    shots.bench.update(|s, w, cx| {
        s.land_setting(
            Group::General,
            "sleep after minutes time performance",
            w,
            cx,
        )
    })?;
    shots.film("landed", 6)?;
    shots.take("landed")?;
    Ok(())
}
