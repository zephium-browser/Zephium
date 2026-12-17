//! Synthetic loopback fixtures for common app views, in the
//! structure the real apps render: Slack's virtual message list, Gmail's
//! inbox grid, Calendar's event chips, Linear's issue rows, Notion's recent
//! pages and GitHub's notifications. The view readers read them as records.

/// One app's view: its path on the loopback account site, the fact its
/// rows carry, and its page.
pub(super) struct AppView {
    pub path: &'static str,
    pub fact: &'static str,
    pub html: &'static str,
}

pub(super) const VIEWS: [AppView; 6] = [
    AppView {
        path: "/app/slack",
        fact: "review of the export patch before 11",
        html: SLACK,
    },
    AppView {
        path: "/app/gmail",
        fact: "Invoice 2030-042 is due April 9",
        html: GMAIL,
    },
    AppView {
        path: "/app/calendar",
        fact: "Poster review with Avery",
        html: CALENDAR,
    },
    AppView {
        path: "/app/linear",
        fact: "Print preview omits image captions",
        html: LINEAR,
    },
    AppView {
        path: "/app/notion",
        fact: "Checklist for the spring workshop",
        html: NOTION,
    },
    AppView {
        path: "/app/github",
        fact: "Fix the print preview layout",
        html: GITHUB,
    },
];

/// A mail app whose views are routes in the address fragment: the address
/// moves between them and no document loads.
pub(super) const ROUTED_PATH: &str = "/edit/webmail-routes";

pub(super) fn routed(path: &str) -> Option<&'static str> {
    (path == ROUTED_PATH).then_some(ROUTED)
}

pub(super) fn view(path: &str) -> Option<&'static AppView> {
    VIEWS.iter().find(|view| view.path == path)
}

const ROUTED: &str = r##"<!doctype html><html><head><meta charset="utf-8"><title>Mail</title></head><body>
<nav aria-label="Mailboxes"><a href="/edit/webmail-routes">Inbox</a> <button id="drafts">Drafts</button></nav>
<main id="view"></main>
<script>
var views={
  inbox:'<h1>Inbox</h1><div role="list" aria-label="Messages"><div role="listitem">Jordan: Workshop schedule</div></div>',
  drafts:'<h1>Drafts</h1><div role="list" aria-label="Messages"><div role="listitem">Draft: Checklist for the spring workshop</div></div>'
};
function show(){
  var name=location.hash.slice(1).split('?')[0]||'inbox';
  document.getElementById('view').innerHTML=views[name]||'<h1>Not found</h1>';
}
addEventListener('hashchange',show);
document.getElementById('drafts').addEventListener('click',function(){ location.hash='drafts'; });
if(!location.hash) location.hash='inbox';
show();
</script></body></html>"##;

const SLACK: &str = r##"<!doctype html><html><head><meta charset="utf-8"><title>launch (Channel) - Acme - Slack</title></head><body>
<div class="p-client_container"><div class="p-client">
<nav class="p-tab_rail" aria-label="Workspace"><button aria-label="Home">Home</button><button aria-label="Activity">Activity</button></nav>
<div class="p-channel_sidebar" role="navigation" aria-label="Channels and direct messages">
<div role="tree" aria-label="Channels and direct messages">
<div role="treeitem" aria-level="1" aria-selected="false"><span class="p-channel_sidebar__name">general</span></div>
<div role="treeitem" aria-level="1" aria-selected="true"><span class="p-channel_sidebar__name">launch</span></div>
<div role="treeitem" aria-level="1" aria-selected="false"><span class="p-channel_sidebar__name">design</span></div>
<div role="treeitem" aria-level="1" aria-selected="false"><span class="p-channel_sidebar__name">Casey Reed</span></div>
</div></div>
<div class="p-workspace__primary_view" role="main">
<div class="p-view_header"><h1 class="p-view_header__channel_title">launch</h1></div>
<div class="c-virtual_list c-message_list" role="list" aria-label="launch (channel)">
<div role="listitem" class="c-virtual_list__item"><div class="c-message_list__day_divider" role="separator"><button class="c-message_list__day_divider__label__pill">Yesterday</button></div></div>
<div role="listitem" class="c-virtual_list__item"><div class="c-message_kit__background" data-qa="message_container"><div class="c-message_kit__gutter__right">
<span class="c-message__sender"><button class="c-message__sender_button" data-qa="message_sender_name">Morgan Vale</button></span>
<a class="c-timestamp" href="/archives/C00SAMPLE/p1901272800" aria-label="Yesterday at 5:48:10 PM"><span class="c-timestamp__label">5:48 PM</span></a>
<div class="c-message_kit__blocks"><div class="p-rich_text_section">The workshop guide is ready for comments</div></div></div></div></div>
<div role="listitem" class="c-virtual_list__item"><div class="c-message_list__day_divider" role="separator"><button class="c-message_list__day_divider__label__pill">Today</button></div></div>
<div role="listitem" class="c-virtual_list__item"><div class="c-message_kit__background" data-qa="message_container"><div class="c-message_kit__gutter__right">
<span class="c-message__sender"><button class="c-message__sender_button" data-qa="message_sender_name">Casey Reed</button></span>
<a class="c-timestamp" href="/archives/C00SAMPLE/p1901351642" aria-label="Today at 9:14:02 AM"><span class="c-timestamp__label">9:14 AM</span></a>
<div class="c-message_kit__blocks"><div class="p-rich_text_section">@you can I get a review of the export patch before 11? The demo depends on it</div></div>
<div class="c-reaction_bar"><button class="c-reaction" aria-label="2 reactions, react with eyes emoji"><span>2</span></button></div></div></div></div>
<div role="listitem" class="c-virtual_list__item"><div class="c-message_kit__background" data-qa="message_container"><div class="c-message_kit__gutter__right">
<span class="c-message__sender"><button class="c-message__sender_button" data-qa="message_sender_name">Avery Park</button></span>
<a class="c-timestamp" href="/archives/C00SAMPLE/p1901354560" aria-label="Today at 10:02:40 AM"><span class="c-timestamp__label">10:02 AM</span></a>
<div class="c-message_kit__blocks"><div class="p-rich_text_section">The poster is ready to print on Friday</div></div></div></div></div>
</div>
<div class="p-message_input" role="textbox" contenteditable="true" aria-label="Message #launch"></div>
</div></div></div></body></html>"##;

const GMAIL: &str = r##"<!doctype html><html><head><meta charset="utf-8"><title>Inbox (3) - reader@example.com - Gmail</title></head><body>
<div class="nH"><div role="navigation" aria-label="Main menu"><a href="#inbox" aria-label="Inbox 3 unread">Inbox</a><a href="#starred">Starred</a><a href="#sent">Sent</a></div>
<div role="main"><div class="aeH"><div role="button" aria-label="Refresh">Refresh</div><span class="Dj">1–3 of 3</span></div>
<table class="F cf zt" role="grid" aria-label="Inbox"><tbody>
<tr class="zA zE" role="row" tabindex="-1"><td class="oZ-x3 xY" role="gridcell"><div role="checkbox" aria-label="Select" aria-checked="false"></div></td>
<td class="yX xY"><div class="yW"><span class="bA4"><span class="yP" email="billing@example.com" name="Sample Billing">Sample Billing</span></span></div></td>
<td class="xY a4W" role="link"><div class="xS"><div class="xT"><span class="bog"><span>Invoice 2030-042 is due April 9</span></span><span class="y2"> - Your March room rental totals €62.40 and will be charged on April 9.</span></div></div></td>
<td class="xW xY"><span title="Tue, Apr 2, 2030, 8:02 AM" aria-label="8:02 AM"><span>8:02 AM</span></span></td></tr>
<tr class="zA zE" role="row" tabindex="-1"><td class="oZ-x3 xY" role="gridcell"><div role="checkbox" aria-label="Select" aria-checked="false"></div></td>
<td class="yX xY"><div class="yW"><span class="bA4"><span class="yP" email="jordan@example.com" name="Jordan Lane">Jordan Lane</span></span></div></td>
<td class="xY a4W" role="link"><div class="xS"><div class="xT"><span class="bog"><span>Workshop handout for Friday</span></span><span class="y2"> - Can you send the map insert by Thursday noon?</span></div></div></td>
<td class="xW xY"><span title="Tue, Apr 2, 2030, 7:41 AM" aria-label="7:41 AM"><span>7:41 AM</span></span></td></tr>
<tr class="zA yO" role="row" tabindex="-1"><td class="oZ-x3 xY" role="gridcell"><div role="checkbox" aria-label="Select" aria-checked="false"></div></td>
<td class="yX xY"><div class="yW"><span class="bA4"><span class="yP" email="updates@example.com" name="GitHub">GitHub</span></span></div></td>
<td class="xY a4W" role="link"><div class="xS"><div class="xT"><span class="bog"><span>[acme/app] Release v1.4.0 published</span></span><span class="y2"> - The release includes 23 merged pull requests.</span></div></div></td>
<td class="xW xY"><span title="Mon, Apr 1, 2030, 6:10 PM" aria-label="Apr 1"><span>Apr 1</span></span></td></tr>
</tbody></table></div></div></body></html>"##;

const CALENDAR: &str = r##"<!doctype html><html><head><meta charset="utf-8"><title>Google Calendar - Tuesday, April 2, 2030</title></head><body>
<header role="banner"><div role="button" aria-label="Today">Today</div><div role="button" aria-label="Previous day"></div><div role="button" aria-label="Next day"></div><h1>April 2, 2030</h1></header>
<div role="main"><div role="grid" aria-label="Tuesday, April 2, 2030"><div role="row"><div role="columnheader">TUE 2</div></div>
<div role="row"><div role="gridcell" data-datekey="24002">
<div role="button" data-eventchip="" aria-label="9:15am to 9:30am, Standup, Casey Reed, Accepted, Google Meet, April 2, 2030"><div aria-hidden="true"><span>Standup</span><span>9:15 – 9:30am</span></div></div>
<div role="button" data-eventchip="" aria-label="11am to 12pm, Export patch review, Needs RSVP, Room Cedar 4, April 2, 2030"><div aria-hidden="true"><span>Export patch review</span><span>11am – 12pm</span></div></div>
<div role="button" data-eventchip="" aria-label="2:30pm to 3:15pm, Poster review with Avery, Accepted, Figma, April 2, 2030"><div aria-hidden="true"><span>Poster review with Avery</span><span>2:30 – 3:15pm</span></div></div>
</div></div></div></div></body></html>"##;

const LINEAR: &str = r##"<!doctype html><html><head><meta charset="utf-8"><title>My issues › Assigned</title></head><body>
<nav aria-label="Sidebar"><a href="/acme/my-issues/assigned">My issues</a><a href="/acme/inbox">Inbox</a><a href="/acme/team/DOC/active">Active issues</a></nav>
<main><header><h1>My issues</h1><div role="tablist"><button role="tab" aria-selected="true">Assigned</button><button role="tab" aria-selected="false">Created</button></div></header>
<div class="ListView"><div class="ListGroupHeader"><span>In Progress</span><span>2</span></div>
<a class="ListItem" href="/acme/issue/DOC-24/missing-captions"><span class="Priority" aria-label="Urgent priority"></span><span class="Identifier">DOC-24</span><span class="Status" aria-label="In Progress"></span><span class="Title">Print preview omits image captions</span><span class="Labels">Bug</span><span class="Due">Due Apr 4</span></a>
<a class="ListItem" href="/acme/issue/DOC-25/legend-padding"><span class="Priority" aria-label="High priority"></span><span class="Identifier">DOC-25</span><span class="Status" aria-label="In Progress"></span><span class="Title">Chart legend needs more padding</span><span class="Labels">Frame</span></a>
<div class="ListGroupHeader"><span>Todo</span><span>1</span></div>
<a class="ListItem" href="/acme/issue/DOC-26/index-export"><span class="Priority" aria-label="Medium priority"></span><span class="Identifier">DOC-26</span><span class="Status" aria-label="Todo"></span><span class="Title">Add an index to the print export</span></a>
</div></main></body></html>"##;

const NOTION: &str = r##"<!doctype html><html><head><meta charset="utf-8"><title>Home</title></head><body>
<nav class="notion-sidebar" aria-label="Sidebar"><div role="tree" aria-label="Private"><div role="treeitem">Roadmap</div><div role="treeitem">Meeting notes</div></div></nav>
<main class="notion-frame"><h1>Good morning</h1><section aria-label="Recently visited"><h2>Recently visited</h2>
<div class="notion-scroller"><div role="list">
<div role="listitem"><a href="/acme/Workshop-checklist-0001" class="notion-home-card"><div class="card-title">Checklist for the spring workshop</div><div class="card-meta">Edited 2h ago by Casey</div></a></div>
<div role="listitem"><a href="/acme/Print-samples-0002" class="notion-home-card"><div class="card-title">Print sample notes</div><div class="card-meta">Edited yesterday by you</div></a></div>
<div role="listitem"><a href="/acme/Venue-layout-0003" class="notion-home-card"><div class="card-title">Venue layout</div><div class="card-meta">Edited Mar 29 by Jordan</div></a></div>
</div></div></section></main></body></html>"##;

const GITHUB: &str = r##"<!doctype html><html><head><meta charset="utf-8"><title>Notifications</title></head><body>
<header class="AppHeader" role="banner"><a href="/" aria-label="Homepage">GitHub</a><nav aria-label="Global"><a href="/pulls">Pull requests</a><a href="/issues">Issues</a></nav></header>
<main><div class="notifications-v2"><nav aria-label="Notifications filters"><a href="/notifications?query=reason%3Areview-requested">Review requested</a><a href="/notifications?query=reason%3Amention">Mentioned</a></nav>
<h1 class="sr-only">Notifications</h1>
<ul class="notifications-list" aria-label="Notifications">
<li class="notifications-list-item notification-unread"><a class="notification-list-item-link" href="/acme/app/pull/412"><span class="text-small">acme/app #412</span><p class="markdown-title">Fix the print preview layout</p><span class="text-small">review requested</span></a><relative-time datetime="2030-04-02T06:40:00Z">2 hours ago</relative-time></li>
<li class="notifications-list-item notification-unread"><a class="notification-list-item-link" href="/acme/app/issues/398"><span class="text-small">acme/app #398</span><p class="markdown-title">Empty captions break the preview</p><span class="text-small">mention</span></a><relative-time datetime="2030-04-01T15:02:00Z">yesterday</relative-time></li>
<li class="notifications-list-item"><a class="notification-list-item-link" href="/acme/site/pull/57"><span class="text-small">acme/site #57</span><p class="markdown-title">Update the workshop schedule</p><span class="text-small">author</span></a><relative-time datetime="2030-03-31T09:10:00Z">2 days ago</relative-time></li>
</ul></div></main></body></html>"##;
