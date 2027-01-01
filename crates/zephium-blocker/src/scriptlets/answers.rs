//! The scriptlets that answer a question about cookies. Only the rules
//! against those questions can call them, so what the other lists may do
//! stays as it is.
use super::Scriptlet;

pub(super) const HELPERS: &[Scriptlet] = &[
    Scriptlet {
        name: "zephium-answer.fn",
        aliases: &[],
        trusted: false,
        dependencies: &[],
        source: include_str!("answer.js"),
    },
    Scriptlet {
        name: "zephium-store-cookie.fn",
        aliases: &[],
        trusted: false,
        dependencies: &[],
        source: include_str!("store-cookie.js"),
    },
    Scriptlet {
        name: "zephium-store-item.fn",
        aliases: &[],
        trusted: false,
        dependencies: &["zephium-answer.fn"],
        source: include_str!("store-item.js"),
    },
    Scriptlet {
        name: "zephium-when-there.fn",
        aliases: &[],
        trusted: false,
        dependencies: &[],
        source: include_str!("when-there.js"),
    },
    Scriptlet {
        name: "zephium-choice.fn",
        aliases: &[],
        trusted: false,
        dependencies: &[],
        source: CHOICE,
    },
];

pub(super) const SCRIPTLETS: &[Scriptlet] = &[
    Scriptlet {
        name: "set-cookie.js",
        aliases: &[],
        trusted: false,
        dependencies: &["zephium-answer.fn", "zephium-store-cookie.fn"],
        source: include_str!("set-cookie.js"),
    },
    Scriptlet {
        name: "set-cookie-reload.js",
        aliases: &[],
        trusted: false,
        dependencies: &["set-cookie.js"],
        source: include_str!("set-cookie-reload.js"),
    },
    Scriptlet {
        name: "set-local-storage-item.js",
        aliases: &[],
        trusted: false,
        dependencies: &["zephium-store-item.fn"],
        source: include_str!("set-local-storage-item.js"),
    },
    Scriptlet {
        name: "set-session-storage-item.js",
        aliases: &[],
        trusted: false,
        dependencies: &["zephium-store-item.fn"],
        source: include_str!("set-session-storage-item.js"),
    },
    Scriptlet {
        name: "remove-class.js",
        aliases: &["rc.js"],
        trusted: false,
        dependencies: &["zephium-when-there.fn"],
        source: include_str!("remove-class.js"),
    },
    Scriptlet {
        name: "set-attr.js",
        aliases: &[],
        trusted: false,
        dependencies: &["zephium-when-there.fn"],
        source: include_str!("set-attr.js"),
    },
    Scriptlet {
        name: "remove-cookie.js",
        aliases: &["cookie-remover.js"],
        trusted: false,
        dependencies: &["zephium-guard.fn"],
        source: include_str!("remove-cookie.js"),
    },
    Scriptlet {
        name: "trusted-set-cookie.js",
        aliases: &[],
        trusted: true,
        dependencies: &["zephium-answer.fn", "zephium-store-cookie.fn"],
        source: include_str!("trusted-set-cookie.js"),
    },
    Scriptlet {
        name: "trusted-set-cookie-reload.js",
        aliases: &[],
        trusted: true,
        dependencies: &["trusted-set-cookie.js"],
        source: include_str!("trusted-set-cookie-reload.js"),
    },
    Scriptlet {
        name: "trusted-set-local-storage-item.js",
        aliases: &[],
        trusted: true,
        dependencies: &["zephium-store-item.fn"],
        source: include_str!("trusted-set-local-storage-item.js"),
    },
    Scriptlet {
        name: "trusted-set-session-storage-item.js",
        aliases: &[],
        trusted: true,
        dependencies: &["zephium-store-item.fn"],
        source: include_str!("trusted-set-session-storage-item.js"),
    },
    Scriptlet {
        name: "trusted-click-element.js",
        aliases: &[],
        trusted: true,
        dependencies: &["zephium-choice.fn"],
        source: include_str!("trusted-click-element.js"),
    },
];

pub(super) const CHOICE: &str = include_str!("choice.js");
pub(super) const NOTICE: &str = include_str!("notice.js");
/// Runs on every page after the rules: a question no list knows.
pub(super) const QUESTION: &str = include_str!("zephium-refuse-question.js");
