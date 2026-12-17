//! Sites a run works on as the person: which session each page opens in and
//! when the person is asked first. Independent of the lead's turn format.
use std::collections::BTreeMap;
use zephium_core::{
    ids::ProfileId,
    work::{
        port::{WorkReply, WorkRequest},
        runtime::{
            WorkExecutionAuthorization, WorkPageOutcomeV1, WorkRuntimeProjection, WorkStepKindV1,
            WorkStepStatus,
        },
        sites::*,
        WorkError, WorkExecutionId,
    },
};

/// Sites whose session the agent never uses unless the person lifts them to
/// ask: banks and payments, password managers, health and tax portals.
pub const SENSITIVE_SITES: &[&str] = &[
    "1password.com",
    "bitwarden.com",
    "lastpass.com",
    "dashlane.com",
    "keepersecurity.com",
    "proton.me",
    "paypal.com",
    "stripe.com",
    "wise.com",
    "revolut.com",
    "venmo.com",
    "cash.app",
    "coinbase.com",
    "binance.com",
    "kraken.com",
    "robinhood.com",
    "schwab.com",
    "fidelity.com",
    "vanguard.com",
    "etrade.com",
    "chase.com",
    "bankofamerica.com",
    "wellsfargo.com",
    "citi.com",
    "capitalone.com",
    "usbank.com",
    "americanexpress.com",
    "discover.com",
    "hsbc.com",
    "hsbc.co.uk",
    "barclays.co.uk",
    "lloydsbank.com",
    "natwest.com",
    "santander.com",
    "santander.pl",
    "ing.com",
    "ing.pl",
    "pkobp.pl",
    "ipko.pl",
    "mbank.pl",
    "pekao.com.pl",
    "bnpparibas.pl",
    "aliorbank.pl",
    "millenniumbank.pl",
    "credit-agricole.pl",
    "n26.com",
    "monzo.com",
    "starlingbank.com",
    "deutsche-bank.de",
    "commerzbank.de",
    "sparkasse.de",
    "bnpparibas.fr",
    "credit-agricole.fr",
    "mychart.org",
    "mychart.com",
    "patient.info",
    "healthcare.gov",
    "nhs.uk",
    "irs.gov",
    "ssa.gov",
    "login.gov",
    "id.me",
    "gov.uk",
    "gov.pl",
    "podatki.gov.pl",
    "epuap.gov.pl",
    "zus.pl",
];

/// People's names for common sites and where their signed-in app starts.
const VENDORS: &[(&str, &str, Option<&str>)] = &[
    ("slack.com", "Slack", Some("https://app.slack.com/client")),
    ("notion.so", "Notion", None),
    ("notion.com", "Notion", Some("https://app.notion.com/")),
    ("google.com", "Google", None),
    ("github.com", "GitHub", None),
    (
        "linkedin.com",
        "LinkedIn",
        Some("https://www.linkedin.com/feed/"),
    ),
    ("airbnb.com", "Airbnb", None),
    (
        "figma.com",
        "Figma",
        Some("https://www.figma.com/files/recents-and-sharing"),
    ),
    ("x.com", "X", Some("https://x.com/home")),
    ("facebook.com", "Facebook", None),
    ("instagram.com", "Instagram", None),
    ("amazon.com", "Amazon", None),
    ("booking.com", "Booking.com", None),
    ("trello.com", "Trello", None),
    ("asana.com", "Asana", Some("https://app.asana.com/")),
    ("linear.app", "Linear", Some("https://linear.app/login")),
    (
        "todoist.com",
        "Todoist",
        Some("https://app.todoist.com/app"),
    ),
    (
        "discord.com",
        "Discord",
        Some("https://discord.com/channels/@me"),
    ),
    ("reddit.com", "Reddit", None),
    ("youtube.com", "YouTube", None),
    (
        "dropbox.com",
        "Dropbox",
        Some("https://www.dropbox.com/home"),
    ),
    ("atlassian.com", "Atlassian", None),
    ("hubspot.com", "HubSpot", Some("https://app.hubspot.com/")),
    ("salesforce.com", "Salesforce", None),
    ("shopify.com", "Shopify", None),
    ("microsoft.com", "Microsoft", None),
    (
        "office.com",
        "Microsoft 365",
        Some("https://www.office.com/"),
    ),
    (
        "live.com",
        "Outlook",
        Some("https://outlook.live.com/mail/"),
    ),
];

/// The sites of services a person names by their name ("check my Slack and
/// Todoist"), as if they had named the sites themselves.
pub fn named_services(text: &str) -> Vec<String> {
    const ALSO: &[(&str, &str)] = &[("gmail", "google.com"), ("allegro", "allegro.pl")];
    let mut words = Vec::new();
    let mut hosts = Vec::new();
    for token in text.split_whitespace() {
        let token = token.trim_matches(|c: char| {
            matches!(
                c,
                '(' | ')' | '[' | ']' | '<' | '>' | ',' | '\'' | '"' | '`'
            )
        });
        if token.contains(['/', '@', '?', '=']) {
            let url = if token.contains("://") {
                token.to_owned()
            } else {
                format!("https://{token}")
            };
            if let Some(host) = site_of(&url) {
                hosts.push(host);
            }
            continue;
        }
        words.extend(
            token
                .split(|c: char| !c.is_alphanumeric() && c != '.')
                .map(|word| word.trim_matches('.').to_lowercase()),
        );
    }
    let named = |name: &str| {
        let name = name.to_lowercase();
        words
            .iter()
            .any(|word| *word == name || word.strip_suffix(".com") == Some(&name))
    };
    let mut sites: Vec<String> = Vec::new();
    for (site, name, _) in VENDORS {
        if (named(name) || hosts.iter().any(|host| host == site))
            && !sites.iter().any(|known| known == site)
        {
            sites.push((*site).to_owned());
        }
    }
    for (name, site) in ALSO {
        if (named(name) || hosts.iter().any(|host| host == site))
            && !sites.iter().any(|known| known == site)
        {
            sites.push((*site).to_owned());
        }
    }
    sites
}

pub fn is_sensitive(site: &str) -> bool {
    SENSITIVE_SITES.contains(&site)
}

/// What a person calls this site: a known vendor, else the site itself.
pub fn site_name(site: &str) -> String {
    VENDORS
        .iter()
        .find(|(known, ..)| *known == site)
        .map_or_else(|| site.to_owned(), |(_, name, _)| (*name).to_owned())
}

/// Daily apps opened at their bare address start on the view a person reads
/// them from: Calendar's day, Gmail's inbox, GitHub's notifications.
const APP_VIEWS: &[(&str, &[&str], &str)] = &[
    (
        "calendar.google.com",
        &[
            "/",
            "/calendar",
            "/calendar/",
            "/calendar/r",
            "/calendar/u/0/r",
        ],
        "https://calendar.google.com/calendar/u/0/r/day",
    ),
    (
        "mail.google.com",
        &["/", "/mail", "/mail/"],
        "https://mail.google.com/mail/u/0/",
    ),
    ("github.com", &["/"], "https://github.com/notifications"),
];

/// Where a read of a daily app's views starts: the app's own home, which
/// opens the person's workspace, instead of a view address the model
/// guessed. A Slack channel or conversation the address names is kept.
pub fn view_home(url: &str) -> Option<&'static str> {
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str()?.trim_start_matches("www.");
    if host == "app.slack.com" || host == "slack.com" || host.ends_with(".slack.com") {
        let conversation = parsed
            .path_segments()
            .and_then(|mut segments| segments.nth(2))
            .is_some_and(|id| {
                id.len() >= 8
                    && matches!(id.as_bytes()[0], b'C' | b'D' | b'G')
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            });
        return (!conversation).then_some("https://app.slack.com/client");
    }
    // Preserve explicit workspace and sign-in routes. The vendor's bare-root
    // entry below is distinct from a page the person actually requested.
    None
}

/// A daily app that is also the public web: a task about its public pages
/// (GitHub's projects) starts where it was sent, not on the person's view.
pub fn public_app(url: &str) -> bool {
    url::Url::parse(url).ok().is_some_and(|url| {
        url.host_str()
            .is_some_and(|host| host.trim_start_matches("www.") == "github.com")
    })
}

/// A bare site's own start page for a page task, when the vendor has one.
pub fn entry_url(url: &str) -> Option<&'static str> {
    let parsed = url::Url::parse(url).ok()?;
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return None;
    }
    let host = parsed.host_str()?.trim_start_matches("www.");
    if let Some((_, _, view)) = APP_VIEWS
        .iter()
        .find(|(known, paths, _)| *known == host && paths.contains(&parsed.path()))
    {
        return Some(view);
    }
    if parsed.path() != "/" {
        return None;
    }
    let site = site_of(url)?;
    VENDORS
        .iter()
        .find(|(known, ..)| *known == site)
        .and_then(|(_, _, entry)| *entry)
        .filter(|entry| site_of(entry).as_deref() == Some(site.as_str()))
}

/// Whether a page is in an app a person only uses signed in: their inbox,
/// calendar, messages, docs or issues. Such pages are worked on as the
/// person; any other page is a public read unless the task is about their
/// own account there.
pub fn personal_page(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    let Some(host) = parsed
        .host_str()
        .map(|h| h.trim_start_matches("www.").to_ascii_lowercase())
    else {
        return false;
    };
    const APPS: &[&str] = &[
        "mail.google.com",
        "calendar.google.com",
        "drive.google.com",
        "docs.google.com",
        "meet.google.com",
        "outlook.live.com",
        "outlook.office.com",
        "linear.app",
        "app.slack.com",
        "notion.so",
        "app.notion.com",
    ];
    if APPS.contains(&host.as_str()) {
        return true;
    }
    if host == "github.com" {
        let first = parsed
            .path_segments()
            .and_then(|mut s| s.next())
            .unwrap_or("");
        return matches!(first, "" | "notifications" | "pulls" | "issues");
    }
    site_of(url).is_some_and(|site| {
        VENDORS
            .iter()
            .any(|(known, _, entry)| *known == site && entry.is_some())
    })
}

fn account_noun(word: &str) -> bool {
    matches!(
        word,
        "account"
            | "order"
            | "orders"
            | "inbox"
            | "messages"
            | "mail"
            | "email"
            | "calendar"
            | "tasks"
            | "issues"
            | "drafts"
            | "files"
            | "workspace"
            | "bookings"
            | "reservations"
            | "balance"
            | "saved"
            | "lists"
            | "notifications"
    )
}

pub(crate) fn account_goal(goal: &str) -> bool {
    goal.split(|c: char| !c.is_alphabetic())
        .any(|word| account_noun(&word.to_lowercase()))
}

/// A grant applies to the account task the person requested on this service.
pub(crate) fn account_request(said: &str, site: &str, url: &str) -> bool {
    let said = said.to_lowercase();
    let host = host_of(url).unwrap_or_default();
    let names = |word: &str| crate::work_agent::names_site(word, site);
    said.split([';', '\n', ','])
        .flat_map(|part| part.split(" and "))
        .any(|part| {
            let words: Vec<_> = part
                .split_whitespace()
                .map(|w| w.trim_end_matches(['.', '?', '!']))
                .collect();
            let own = |word: &str| matches!(word, "my" | "our");
            // A clause pointing the account data at another named site cannot opt this site in.
            if words.windows(2).any(|w| {
                matches!(w[0], "on" | "from" | "at")
                    && !names(w[1])
                    && !named_services(w[1]).is_empty()
            }) {
                return false;
            }
            let account_app = match host.as_str() {
                "mail.google.com" => &["gmail", "inbox", "email"][..],
                "calendar.google.com" => &["calendar"][..],
                "drive.google.com" => &["drive"][..],
                _ => &[],
            };
            if words
                .windows(2)
                .any(|w| own(w[0]) && account_app.contains(&w[1]))
            {
                return true;
            }
            if !names(part)
                || (site == "google.com" && words.contains(&"gmail") && host != "mail.google.com")
            {
                return false;
            }
            words.windows(2).any(|w| own(w[0]) && account_noun(w[1]))
                || words
                    .windows(3)
                    .any(|w| own(w[0]) && names(w[1]) && account_noun(w[2]))
                || (matches!(
                    site,
                    "slack.com" | "notion.so" | "notion.com" | "todoist.com" | "linear.app"
                ) || !account_app.is_empty())
                    && matches!(words.as_slice(),
                [name] | [name, "again"] | ["check" | "open" | "my" | "our", name] if names(name))
                || site == "slack.com" && words.iter().any(|w| w.starts_with('#') && w.len() > 1)
        })
}

/// The page's host, for its session badge.
pub fn host_of(url: &str) -> Option<String> {
    url::Url::parse(url).ok()?.host_str().map(str::to_owned)
}

/// The registrable domain a page is on.
pub fn site_of(url: &str) -> Option<String> {
    let target = zephium_agentic::ContextNavigationTarget::parse(url).ok()?;
    zephium_agentic::registrable_site(&target)
}

/// Which storage a page opens in.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SiteSession {
    /// The person's own session on the site, under this run's account key.
    Yours {
        site: String,
        account: String,
    },
    Continuation(SiteContinuation),
    /// Work-owned website data, isolated from the person's browser session.
    Private,
}

#[derive(Clone, Debug)]
pub struct SiteContinuation {
    session: zephium_agentic::WorkBrowserSession,
    execution: WorkExecutionId,
    origin: url::Origin,
    account: zephium_agentic::AgentAccountId,
}

impl PartialEq for SiteContinuation {
    fn eq(&self, other: &Self) -> bool {
        self.account == other.account
    }
}
impl Eq for SiteContinuation {}

impl SiteContinuation {
    pub(crate) fn from_person(
        offer: SiteContinuationOffer,
        probe: &crate::work_runtime::WorkAttemptProbe,
    ) -> Self {
        Self {
            session: probe.browser_session(),
            execution: probe.execution(),
            origin: offer.origin,
            account: zephium_agentic::AgentAccountId::generate(),
        }
    }

    pub fn account_for(
        &self,
        probe: &crate::work_runtime::WorkAttemptProbe,
        url: &str,
    ) -> Option<zephium_agentic::AgentAccountId> {
        self.admits(&probe.browser_session(), probe.execution(), url)
            .then_some(self.account)
    }

    fn admits(
        &self,
        session: &zephium_agentic::WorkBrowserSession,
        execution: WorkExecutionId,
        url: &str,
    ) -> bool {
        self.session.id() == session.id()
            && self.execution == execution
            && self.session.is_current()
            && zephium_agentic::ContextNavigationTarget::parse(url).is_ok_and(|target| {
                target.as_url().origin() == self.origin
                    && zephium_agentic::WorkBrowserDocumentPolicy::SiteSession
                        .admits_request(&target)
            })
    }
}

pub(crate) struct SiteContinuationOffer {
    origin: url::Origin,
    pub(crate) url: String,
}

pub(crate) fn sign_in_wall(outcome: WorkPageOutcomeV1) -> bool {
    matches!(
        outcome,
        WorkPageOutcomeV1::NeedsSignIn
            | WorkPageOutcomeV1::ReadBlocked {
                reason: zephium_core::work::runtime::WorkReadFailure::LoginRequired
            }
    )
}

pub(crate) fn continuation_offer(
    state: &WorkRuntimeProjection,
    intent: &zephium_ipc::work::WorkSignedInV1,
) -> Result<SiteContinuationOffer, WorkError> {
    let zephium_ipc::work::WorkSignedInV1::ContinueSite { execution, step } = *intent else {
        return Err(WorkError::Invalid);
    };
    let previous = state
        .executions
        .last()
        .filter(|previous| {
            previous.id == execution
                && previous.status.terminal()
                && previous.authorization == WorkExecutionAuthorization::UserDirectedAgent
                && previous.agent_grant().is_some_and(|grant| !grant.private)
                && previous.spec.request.as_deref() == Some(state.work.objective.as_str())
        })
        .ok_or(WorkError::Invalid)?;
    let step = previous
        .steps
        .iter()
        .find(|fact| {
            fact.id == step
                && fact.status == WorkStepStatus::Failed
                && fact.account.is_none()
                && fact
                    .measurements
                    .is_some_and(|m| m.site_session_offer && m.outcome.is_some_and(sign_in_wall))
        })
        .ok_or(WorkError::Invalid)?;
    let WorkStepKindV1::Read { url, .. } = &step.kind else {
        return Err(WorkError::Invalid);
    };
    let target = continuation_target(&state.work.objective, url).ok_or(WorkError::Invalid)?;
    Ok(SiteContinuationOffer {
        origin: target.as_url().origin(),
        url: url.clone(),
    })
}

pub(crate) fn continuation_target(
    objective: &str,
    url: &str,
) -> Option<zephium_agentic::ContextNavigationTarget> {
    let target = zephium_agentic::ContextNavigationTarget::parse(url).ok()?;
    let site = zephium_agentic::registrable_site(&target)?;
    (!is_sensitive(&site)
        && crate::work_agent::names_site(objective, &site)
        && target.as_url().scheme() == "https"
        && zephium_agentic::WorkBrowserDocumentPolicy::SiteSession.admits_request(&target))
    .then_some(target)
}

/// Why a page task works without the person's session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PrivateBecause {
    PrivateRun,
    Never,
    Sensitive,
    Declined,
    /// A public read: the page is not about the person's own account.
    Public,
}

/// What the run does before a page task on a site.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Entry {
    Session(SiteSession),
    Private(PrivateBecause),
    /// Ask the person once: the profile holds a session for the site.
    Ask,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EntryAnswer {
    Allow,
    Always,
    NotNow,
}

pub const ALLOW: &str = "Allow";
pub const NOT_NOW: &str = "Not now";
pub fn always_label(site: &str) -> String {
    format!("Always for {}", site_name(site))
}

/// What a person calls a signed-in service by its host: Gmail and Calendar
/// rather than Google, else the vendor's name, else the site.
pub fn service_name(host: &str) -> String {
    const SERVICES: &[(&str, &str)] = &[
        ("mail.google.com", "Gmail"),
        ("calendar.google.com", "Calendar"),
        ("drive.google.com", "Drive"),
        ("docs.google.com", "Docs"),
        ("meet.google.com", "Meet"),
        ("outlook.live.com", "Outlook"),
        ("outlook.office.com", "Outlook"),
    ];
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if let Some((_, name)) = SERVICES.iter().find(|(known, _)| *known == host) {
        return (*name).to_owned();
    }
    site_of(&format!("https://{host}/")).map_or(host, |site| site_name(&site))
}

/// Names as a person lists them: "Slack", "Slack and Gmail",
/// "Slack, Gmail and Calendar".
fn spoken(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The one short question a run asks before it works in the person's own
/// services, naming each of them; the answer covers them all.
pub fn entry_question_for(names: &[String]) -> (String, Vec<String>) {
    let named = spoken(names);
    (
        zephium_core::work::agent::clip_text(&format!("Work in your {named}?"), 480),
        vec![
            ALLOW.into(),
            zephium_core::work::agent::clip_text(&format!("Always for {named}"), 120),
            NOT_NOW.into(),
        ],
    )
}

/// The question a page asks for its own site when no run question covered it.
pub fn entry_question(site: &str) -> (String, Vec<String>) {
    entry_question_for(&[site_name(site)])
}

/// The person's answer to an entry question, read against its own options.
pub fn entry_answer_to(options: &[String], answer: &str) -> EntryAnswer {
    let answer = answer.trim();
    if answer.eq_ignore_ascii_case(ALLOW) {
        EntryAnswer::Allow
    } else if options
        .get(1)
        .is_some_and(|always| answer.eq_ignore_ascii_case(always))
    {
        EntryAnswer::Always
    } else {
        EntryAnswer::NotNow
    }
}

/// Anything but an exact yes is a no.
pub fn entry_answer(site: &str, answer: &str) -> EntryAnswer {
    let answer = answer.trim();
    if answer.eq_ignore_ascii_case(ALLOW) {
        EntryAnswer::Allow
    } else if answer.eq_ignore_ascii_case(&always_label(site)) {
        EntryAnswer::Always
    } else {
        EntryAnswer::NotNow
    }
}

/// One run's decisions per site, and the profile's standing answers.
#[derive(Default)]
pub struct RunSites {
    private: bool,
    standing: Vec<WorkSiteEntryV1>,
    decided: BTreeMap<String, Option<String>>,
    /// Sites this run works on as the person: their account there.
    account: Vec<String>,
    /// Sites where the person allowed edits for this run.
    edits: Vec<String>,
    continuation: Option<SiteContinuation>,
}
impl RunSites {
    pub fn new(private: bool, standing: Vec<WorkSiteEntryV1>) -> Self {
        Self {
            private,
            standing,
            decided: BTreeMap::new(),
            account: Vec::new(),
            edits: Vec::new(),
            continuation: None,
        }
    }
    pub(crate) fn set_continuation(&mut self, grant: SiteContinuation) {
        self.continuation = Some(grant);
    }

    pub(crate) fn continuation_session(
        &self,
        probe: &crate::work_runtime::WorkAttemptProbe,
        url: &str,
    ) -> Option<SiteSession> {
        let grant = self.continuation.as_ref()?;
        Some(
            if !self.private && grant.account_for(probe, url).is_some() {
                SiteSession::Continuation(grant.clone())
            } else {
                SiteSession::Private
            },
        )
    }

    /// A page task on the site reads what anyone sees there: it never asks,
    /// and where the person is signed in it opens without their session.
    /// Undone by `personal`.
    pub fn public(&mut self, site: &str) {
        self.account.retain(|known| known != site);
    }
    pub(crate) fn public_only(&self, site: &str) -> bool {
        !self.account.iter().any(|known| known == site)
    }
    pub fn personal(&mut self, site: &str) {
        if !self.account.iter().any(|known| known == site) {
            self.account.push(site.to_owned());
        }
    }
    pub fn allow_edits(&mut self, site: &str) {
        if !self.edits.iter().any(|edit| edit == site) {
            self.edits.push(site.to_owned());
        }
    }
    /// Entry refusal also prevents screenshot permission from being used as
    /// an alternative way to disclose this site's account page.
    pub fn image_entry_blocked(&self, site: &str) -> bool {
        self.standing(site) == Some(WorkSiteAccessV1::Never)
            || matches!(self.decided.get(site), Some(None))
    }
    pub fn edits_allowed(&self, site: &str) -> bool {
        self.edits.iter().any(|edit| edit == site)
    }
    fn standing(&self, site: &str) -> Option<WorkSiteAccessV1> {
        self.standing
            .iter()
            .find(|entry| entry.site == site)
            .map(|entry| entry.access)
    }
    /// The person's session for a page task whose entry question waits on
    /// the start page: signed out, it is never asked.
    pub fn tentative(&mut self, site: &str) -> SiteSession {
        self.yours(site)
    }
    fn yours(&mut self, site: &str) -> SiteSession {
        let account = self
            .decided
            .entry(site.to_owned())
            .or_insert(None)
            .get_or_insert_with(|| {
                serde_json::to_value(zephium_agentic::AgentAccountId::generate())
                    .ok()
                    .and_then(|value| value.as_str().map(str::to_owned))
                    .unwrap_or_default()
            })
            .clone();
        SiteSession::Yours {
            site: site.to_owned(),
            account,
        }
    }
    /// A page task's entry: `present` says whether the profile holds a
    /// session for the site (a cookie record, never its contents).
    pub(crate) fn entry_for_read(&mut self, site: &str, present: bool) -> Entry {
        if self.private {
            return Entry::Private(PrivateBecause::PrivateRun);
        }
        if self.public_only(site) {
            let reason = match self.standing(site) {
                Some(WorkSiteAccessV1::Never) => PrivateBecause::Never,
                None if is_sensitive(site) => PrivateBecause::Sensitive,
                _ if matches!(self.decided.get(site), Some(None)) => PrivateBecause::Declined,
                _ => PrivateBecause::Public,
            };
            return Entry::Private(reason);
        }
        self.entry(site, present)
    }

    /// Evaluates account entry after the caller has established account intent.
    pub(crate) fn entry(&mut self, site: &str, present: bool) -> Entry {
        if self.private {
            return Entry::Private(PrivateBecause::PrivateRun);
        }
        match self.decided.get(site) {
            Some(Some(_)) => return Entry::Session(self.yours(site)),
            Some(None) => return Entry::Private(PrivateBecause::Declined),
            None => {}
        }
        match self.standing(site) {
            Some(WorkSiteAccessV1::Never) => return Entry::Private(PrivateBecause::Never),
            Some(WorkSiteAccessV1::Always) if !is_sensitive(site) => {
                return Entry::Session(self.yours(site))
            }
            None if is_sensitive(site) => return Entry::Private(PrivateBecause::Sensitive),
            _ => {}
        }
        match present {
            true => Entry::Ask,
            // Signed out of an account the run works on as the person: there
            // is nothing of theirs to ask about, so it opens in their profile
            // without a question; signing in there is their own act, and the
            // sign-in is theirs in normal browsing too.
            false if self.account.iter().any(|known| known == site) => {
                Entry::Session(self.yours(site))
            }
            // Nothing of the person's to use: the page opens in Work's own
            // website data, which keeps what the site remembers for Work.
            false => Entry::Private(PrivateBecause::Public),
        }
    }
    /// Records the person's answer; Always also needs the standing write.
    pub fn answer(&mut self, site: &str, answer: EntryAnswer) -> Entry {
        match answer {
            EntryAnswer::NotNow => {
                self.decided.insert(site.to_owned(), None);
                Entry::Private(PrivateBecause::Declined)
            }
            EntryAnswer::Allow | EntryAnswer::Always => {
                if answer == EntryAnswer::Always {
                    self.standing.retain(|entry| entry.site != site);
                    self.standing.push(WorkSiteEntryV1 {
                        site: site.to_owned(),
                        access: WorkSiteAccessV1::Always,
                    });
                }
                Entry::Session(self.yours(site))
            }
        }
    }
    /// A plain page read uses the person's session only on a site this run
    /// already works on as them.
    pub fn read_session(&mut self, site: &str, named: bool) -> SiteSession {
        if !self.private
            && !self.public_only(site)
            && !is_sensitive(site)
            && (matches!(self.decided.get(site), Some(Some(_)))
                || (named
                    && !self.decided.contains_key(site)
                    && self.standing(site) == Some(WorkSiteAccessV1::Always)))
        {
            self.yours(site)
        } else {
            SiteSession::Private
        }
    }
    /// Whether the person let this run work on the site as them.
    pub fn works_as_person(&self, site: &str) -> bool {
        if self.public_only(site) {
            return false;
        }
        match self.decided.get(site) {
            Some(decided) => decided.is_some(),
            None => {
                !self.private
                    && !is_sensitive(site)
                    && self.standing(site) == Some(WorkSiteAccessV1::Always)
            }
        }
    }
    /// The decided sites, for the lead's view.
    pub fn view(&self) -> Vec<(String, &'static str)> {
        self.decided
            .iter()
            .map(|(site, account)| {
                (
                    site.clone(),
                    if account.is_some() {
                        "yours"
                    } else {
                        "private"
                    },
                )
            })
            .collect()
    }
}

/// The profile's standing answers.
pub async fn standing(
    handle: &crate::Handle,
    profile: ProfileId,
) -> Result<Vec<WorkSiteEntryV1>, WorkError> {
    call(handle, profile, None).await
}

/// Sets or clears one standing answer and returns the list.
pub async fn set_standing(
    handle: &crate::Handle,
    profile: ProfileId,
    site: String,
    access: Option<WorkSiteAccessV1>,
) -> Result<Vec<WorkSiteEntryV1>, WorkError> {
    validate_site(&site)?;
    if access == Some(WorkSiteAccessV1::Always) && is_sensitive(&site) {
        return Err(WorkError::Invalid);
    }
    call(handle, profile, Some((site, access))).await
}

async fn call(
    handle: &crate::Handle,
    profile: ProfileId,
    set: Option<(String, Option<WorkSiteAccessV1>)>,
) -> Result<Vec<WorkSiteEntryV1>, WorkError> {
    let submitted = crate::work_runtime::admitted(|| {
        handle.submit_work_document(WorkRequest::SiteAccess { set: set.clone() }, Some(profile))
    })
    .await?;
    let response = tokio::time::timeout(std::time::Duration::from_secs(10), submitted)
        .await
        .map_err(|_| WorkError::Unavailable)??;
    match response.reply {
        WorkReply::SiteAccess(entries) if response.profile == profile => Ok(entries),
        _ => Err(WorkError::Invalid),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_in_continuation_admits_only_safe_pages_for_a_site_the_person_named() {
        let task = "Compare SSDs on Allegro";
        assert!(continuation_target(task, "https://allegro.pl/listing?string=ssd").is_some());
        for (request, url) in [
            ("Compare SSDs", "https://allegro.pl/listing"),
            (task, "https://allegro.pl.evil.com/listing"),
            (task, "https://allegro.pl/listing?access_token=secret"),
            (task, "http://allegro.pl/listing"),
            ("Check Paypal", "https://paypal.com/activity"),
            (task, "not a URL"),
        ] {
            assert!(continuation_target(request, url).is_none());
        }
        assert!(RunSites::default().continuation.is_none());
    }

    #[test]
    fn a_session_choice_without_a_settled_offer_cannot_create_a_grant() {
        use zephium_ipc::work::WorkSignedInV1;
        let state = WorkRuntimeProjection {
            version: 1,
            work: zephium_core::work::WorkSnapshot::create(
                2.into(),
                1.into(),
                "Compare SSDs on Allegro".into(),
            )
            .unwrap(),
            executions: vec![],
            interrupted: vec![],
            owners: vec![],
        };
        for intent in [
            WorkSignedInV1::Offer,
            WorkSignedInV1::Declined,
            WorkSignedInV1::Origin {
                origin: "https://allegro.pl".into(),
            },
            WorkSignedInV1::ContinueSite {
                execution: 3.into(),
                step: 4.into(),
            },
        ] {
            assert_eq!(
                continuation_offer(&state, &intent).err(),
                Some(WorkError::Invalid)
            );
        }
    }

    #[test]
    fn a_site_grant_refuses_other_origins_and_runs_and_expires_on_close_or_deadline() {
        use std::time::{Duration, Instant};
        let profile = ProfileId::from(1);
        let work = zephium_core::work::WorkId::from(2);
        let deadline = Instant::now() + Duration::from_secs(60);
        let session = zephium_agentic::WorkBrowserSession::new(profile, work, deadline);
        let execution = WorkExecutionId::from(3);
        let url = "https://allegro.pl/listing?string=ssd";
        let grant = SiteContinuation {
            session: session.clone(),
            execution,
            origin: url::Url::parse(url).unwrap().origin(),
            account: zephium_agentic::AgentAccountId::generate(),
        };
        assert!(grant.admits(&session, execution, url));
        assert!(!grant.admits(&session, execution, "https://konto.allegro.pl/"));
        assert!(!grant.admits(&session, execution, "https://allegro.pl:8443/"));
        assert!(!grant.admits(&session, WorkExecutionId::from(4), url));
        let next = zephium_agentic::WorkBrowserSession::new(profile, work, deadline);
        assert!(!grant.admits(&next, execution, url));
        session.close();
        assert!(!grant.admits(&session, execution, url));
        let expired = zephium_agentic::WorkBrowserSession::new(profile, work, Instant::now());
        let grant = SiteContinuation {
            session: expired.clone(),
            ..grant
        };
        assert!(!grant.admits(&expired, execution, url));
    }

    #[test]
    fn named_public_reads_and_own_orders_choose_different_sessions() {
        for (request, url, expected) in [
            ("Check my inbox", "https://mail.google.com/", true),
            (
                "Check my Gmail inbox and get directions on Google Maps",
                "https://maps.google.com/",
                false,
            ),
            ("Check Slack pricing", "https://slack.com/", false),
            ("Open GitHub", "https://github.com/", false),
            (
                "Find a price on Amazon from my orders on Allegro",
                "https://amazon.com/",
                false,
            ),
            (
                "Find walking time on Google Maps",
                "https://maps.google.com/",
                false,
            ),
            ("Check my orders on Amazon", "https://amazon.com/", true),
            (
                "Find an Amazon price for my trip",
                "https://amazon.com/",
                false,
            ),
            (
                "Read my orders on Amazon and find a route on Google Maps",
                "https://maps.google.com/",
                false,
            ),
        ] {
            let site = site_of(url).unwrap();
            let mut run = RunSites::new(
                false,
                vec![WorkSiteEntryV1 {
                    site: site.clone(),
                    access: WorkSiteAccessV1::Always,
                }],
            );
            if account_request(request, &site, url) {
                run.personal(&site);
            }
            assert_eq!(
                matches!(
                    run.entry_for_read(&site, true),
                    Entry::Session(SiteSession::Yours { .. })
                ),
                expected,
                "{request}"
            );
        }
    }

    #[test]
    fn public_reads_need_current_site_intent_to_use_standing_access() {
        let mut sites = RunSites::new(
            false,
            vec![WorkSiteEntryV1 {
                site: "slack.com".into(),
                access: WorkSiteAccessV1::Always,
            }],
        );
        assert_eq!(sites.read_session("slack.com", false), SiteSession::Private);
        assert_eq!(sites.read_session("slack.com", true), SiteSession::Private);
        sites.personal("slack.com");
        assert!(matches!(
            sites.read_session("slack.com", true),
            SiteSession::Yours { .. }
        ));
    }

    #[test]
    fn screenshot_entry_constraint_only_removes_authority() {
        let mut sites = RunSites::new(
            false,
            vec![WorkSiteEntryV1 {
                site: "example.com".into(),
                access: WorkSiteAccessV1::Never,
            }],
        );
        assert!(sites.image_entry_blocked("example.com"));
        assert!(!sites.image_entry_blocked("other.example"));
        sites.answer("other.example", EntryAnswer::NotNow);
        assert!(sites.image_entry_blocked("other.example"));
        let allowed = RunSites::new(
            false,
            vec![WorkSiteEntryV1 {
                site: "example.com".into(),
                access: WorkSiteAccessV1::Always,
            }],
        );
        assert!(!allowed.image_entry_blocked("example.com"));
        // False is only absence of this refusal; it creates no screenshot choice.
    }
    #[test]
    fn a_service_named_by_name_is_its_site() {
        assert_eq!(
            named_services("Open my Slack and Todoist, then my Gmail"),
            ["slack.com", "todoist.com", "google.com"]
        );
        assert!(
            named_services("a slack rope and linear algebra").contains(&"linear.app".to_owned())
        );
        assert!(named_services("Find a flat").is_empty());
        assert!(named_services("Read https://example.com/slack?next=gmail").is_empty());
        assert_eq!(
            named_services("Read https://slack.com/messages"),
            ["slack.com"]
        );
    }

    #[test]
    fn public_reads_ignore_both_standing_and_current_account_grants() {
        let mut sites = RunSites::new(
            false,
            vec![WorkSiteEntryV1 {
                site: "notion.so".into(),
                access: WorkSiteAccessV1::Always,
            }],
        );
        sites.answer("slack.com", EntryAnswer::Allow);
        for site in ["notion.so", "slack.com"] {
            sites.public(site);
            assert_eq!(
                sites.entry_for_read(site, true),
                Entry::Private(PrivateBecause::Public)
            );
            assert_eq!(sites.read_session(site, true), SiteSession::Private);
            assert!(!sites.works_as_person(site));
        }
    }

    #[test]
    fn work_site_entries_ask_once_and_respect_standing_answers() {
        let mut run = RunSites::new(
            false,
            vec![
                WorkSiteEntryV1 {
                    site: "notion.so".into(),
                    access: WorkSiteAccessV1::Always,
                },
                WorkSiteEntryV1 {
                    site: "reddit.com".into(),
                    access: WorkSiteAccessV1::Never,
                },
            ],
        );
        for site in [
            "slack.com",
            "notion.so",
            "reddit.com",
            "chase.com",
            "figma.com",
        ] {
            run.personal(site);
        }
        assert_eq!(run.entry_for_read("slack.com", true), Entry::Ask);
        assert_eq!(
            run.entry_for_read("fresh.com", false),
            Entry::Private(PrivateBecause::Public)
        );
        assert!(matches!(
            run.entry_for_read("notion.so", true),
            Entry::Session(SiteSession::Yours { .. })
        ));
        assert_eq!(
            run.entry_for_read("reddit.com", true),
            Entry::Private(PrivateBecause::Never)
        );
        assert_eq!(
            run.entry_for_read("chase.com", true),
            Entry::Private(PrivateBecause::Sensitive)
        );
        let mut lifted = RunSites::new(
            false,
            vec![WorkSiteEntryV1 {
                site: "chase.com".into(),
                access: WorkSiteAccessV1::Ask,
            }],
        );
        lifted.personal("chase.com");
        assert_eq!(lifted.entry_for_read("chase.com", true), Entry::Ask);
        let Entry::Session(first) = run.answer("slack.com", EntryAnswer::Allow) else {
            panic!()
        };
        assert_eq!(
            run.entry_for_read("slack.com", true),
            Entry::Session(first.clone())
        );
        assert_eq!(run.read_session("slack.com", true), first);
        assert_eq!(run.read_session("example.com", true), SiteSession::Private);
        run.answer("figma.com", EntryAnswer::NotNow);
        assert_eq!(
            run.entry_for_read("figma.com", true),
            Entry::Private(PrivateBecause::Declined)
        );
        assert_eq!(run.read_session("figma.com", true), SiteSession::Private);
        run.public("lego.com");
        assert_eq!(
            run.entry_for_read("lego.com", true),
            Entry::Private(PrivateBecause::Public)
        );
        run.public("kayak.com");
        assert_eq!(
            run.entry_for_read("kayak.com", false),
            Entry::Private(PrivateBecause::Public)
        );
        assert!(matches!(
            run.entry_for_read("notion.so", true),
            Entry::Session(SiteSession::Yours { .. })
        ));
        run.personal("lego.com");
        assert_eq!(run.entry_for_read("lego.com", true), Entry::Ask);
        // Signed out of an account the run works on as the person: nothing
        // to ask about; the page and the sign-in are in their own profile.
        run.personal("linear.app");
        assert!(matches!(
            run.entry_for_read("linear.app", false),
            Entry::Session(SiteSession::Yours { .. })
        ));
        assert_eq!(
            run.entry_for_read("airbnb.com", false),
            Entry::Private(PrivateBecause::Public)
        );
        let mut private = RunSites::new(true, vec![]);
        assert_eq!(
            private.entry_for_read("slack.com", true),
            Entry::Private(PrivateBecause::PrivateRun)
        );
        assert_eq!(
            private.read_session("slack.com", true),
            SiteSession::Private
        );
        assert_eq!(
            run.view(),
            [
                ("figma.com".to_owned(), "private"),
                ("linear.app".to_owned(), "yours"),
                ("notion.so".to_owned(), "yours"),
                ("slack.com".to_owned(), "yours"),
            ]
        );
    }

    #[test]
    fn work_site_questions_name_the_site_and_read_only_exact_yeses() {
        let (prompt, options) = entry_question("slack.com");
        assert_eq!(prompt, "Work in your Slack?");
        assert_eq!(options, ["Allow", "Always for Slack", "Not now"]);
        let names: Vec<String> = ["app.slack.com", "mail.google.com", "calendar.google.com"]
            .into_iter()
            .map(service_name)
            .collect();
        let (prompt, options) = entry_question_for(&names);
        assert_eq!(prompt, "Work in your Slack, Gmail and Calendar?");
        assert_eq!(
            options,
            ["Allow", "Always for Slack, Gmail and Calendar", "Not now"]
        );
        assert_eq!(
            entry_answer_to(&options, "Always for Slack, Gmail and Calendar"),
            EntryAnswer::Always
        );
        assert_eq!(entry_answer_to(&options, "Allow"), EntryAnswer::Allow);
        assert_eq!(
            entry_answer_to(&options, "Always for Slack"),
            EntryAnswer::NotNow
        );
        assert_eq!(service_name("www.notion.so"), "Notion");
        assert_eq!(service_name("unknown.example.com"), "example.com");
        assert_eq!(entry_answer("slack.com", "allow"), EntryAnswer::Allow);
        assert_eq!(
            entry_answer("slack.com", "Always for Slack"),
            EntryAnswer::Always
        );
        assert_eq!(
            entry_answer("slack.com", "sure, go ahead"),
            EntryAnswer::NotNow
        );
        assert_eq!(
            site_of("https://app.slack.com/client").as_deref(),
            Some("slack.com")
        );
        assert_eq!(
            entry_url("https://slack.com/"),
            Some("https://app.slack.com/client")
        );
        assert_eq!(entry_url("https://slack.com/archives"), None);
        assert!(public_app("https://www.github.com/") && !public_app("https://mail.google.com"));
        assert_eq!(
            entry_url("https://calendar.google.com/"),
            Some("https://calendar.google.com/calendar/u/0/r/day")
        );
        assert_eq!(
            entry_url("https://mail.google.com"),
            Some("https://mail.google.com/mail/u/0/")
        );
        assert_eq!(
            entry_url("https://www.github.com/"),
            Some("https://github.com/notifications")
        );
        assert_eq!(entry_url("https://github.com/sveltejs/svelte"), None);
        assert_eq!(
            entry_url("https://calendar.google.com/calendar/u/0/r/week"),
            None
        );
        assert!(is_sensitive("chase.com") && !is_sensitive("slack.com"));
        for guessed in [
            "https://app.slack.com/client/T01ABCDEF/unreads",
            "https://acme.slack.com/unreads",
            "https://app.slack.com/client/T01ABCDEF/activity-page",
        ] {
            assert_eq!(view_home(guessed), Some("https://app.slack.com/client"));
        }
        assert_eq!(
            view_home("https://app.slack.com/client/T01ABCDEF/C07LAUNCH1"),
            None
        );
        assert_eq!(view_home("https://linear.app/team/my-issues"), None);
        assert_eq!(view_home("https://linear.app/login"), None);
        assert_eq!(
            entry_url("https://linear.app/"),
            Some("https://linear.app/login")
        );
        assert_eq!(entry_url("https://linear.app/team/my-issues"), None);
        assert_eq!(view_home("https://mail.google.com/mail/u/0/"), None);
    }

    #[test]
    fn only_apps_used_signed_in_are_personal_pages() {
        for personal in [
            "https://app.slack.com/client",
            "https://mail.google.com/mail/u/0/",
            "https://calendar.google.com/",
            "https://linear.app/team/my-issues",
            "https://github.com/notifications",
            "https://www.notion.so/",
            "https://app.notion.com/",
        ] {
            assert!(personal_page(personal), "{personal}");
        }
        for public in [
            "https://www.lego.com/en-us/themes/architecture",
            "https://github.com/sveltejs/svelte",
            "https://www.airbnb.com/s/San-Francisco/homes",
            "https://www.google.com/search?q=x",
            "https://vercel.com/pricing",
        ] {
            assert!(!personal_page(public), "{public}");
        }
    }
}
