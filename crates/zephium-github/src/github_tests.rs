use super::*;
use api::{Api, IssueState, Write};
use auth::{Auth, DeviceFlow, Vault, VaultError};
use reqwest::{header::HeaderMap, Method};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use transport::{Request, Response, Transport, MAX_RESPONSE};
use zephium_core::{github, ids::ProfileId};
use zeroize::Zeroizing;

const FIXTURE: &str = "gho_inert00000000000000000000000";
struct MemoryVault {
    bytes: Mutex<Result<Vec<u8>, VaultError>>,
    reads: AtomicUsize,
}
impl MemoryVault {
    fn new(value: Result<Vec<u8>, VaultError>) -> Arc<Self> {
        Arc::new(Self {
            bytes: Mutex::new(value),
            reads: AtomicUsize::new(0),
        })
    }
}
impl Vault for MemoryVault {
    fn read(&self, _: ProfileId) -> Result<Zeroizing<Vec<u8>>, VaultError> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.bytes.lock().unwrap().clone().map(Zeroizing::new)
    }
    fn write(&self, _: ProfileId, b: &[u8]) -> Result<(), VaultError> {
        *self.bytes.lock().unwrap() = Ok(b.to_vec());
        Ok(())
    }
    fn remove(&self, _: ProfileId) -> Result<(), VaultError> {
        *self.bytes.lock().unwrap() = Err(VaultError::Missing);
        Ok(())
    }
}
struct Seen {
    method: Method,
    path: String,
    body: Value,
    headers: HeaderMap,
    authenticated: bool,
}
#[derive(Default)]
struct Fake {
    replies: Mutex<VecDeque<Response>>,
    calls: Mutex<Vec<Seen>>,
}
impl Fake {
    fn loaded(replies: impl IntoIterator<Item = Response>) -> Arc<Self> {
        Arc::new(Self {
            replies: Mutex::new(replies.into_iter().collect()),
            ..Default::default()
        })
    }
}
#[async_trait::async_trait]
impl Transport for Fake {
    async fn send(&self, r: Request<'_>) -> Result<Response, Error> {
        self.calls.lock().unwrap().push(Seen {
            method: r.method,
            path: r.path,
            body: r
                .body
                .as_ref()
                .map(|s| {
                    if r.token.is_some() {
                        serde_json::from_slice(s).unwrap()
                    } else {
                        Value::Object(
                            url::form_urlencoded::parse(s)
                                .map(|(k, v)| (k.into_owned(), Value::String(v.into_owned())))
                                .collect(),
                        )
                    }
                })
                .unwrap_or(Value::Null),
            headers: r.headers,
            authenticated: r.token.is_some(),
        });
        self.replies
            .lock()
            .unwrap()
            .pop_front()
            .ok_or(Error::Offline)
    }
}
fn reply(v: Value) -> Response {
    Response {
        status: 200,
        headers: HeaderMap::new(),
        body: Zeroizing::new(serde_json::to_vec(&v).unwrap()),
    }
}
fn status(status: u16, headers: &[(&'static str, &str)]) -> Response {
    let mut r = reply(Value::Null);
    r.status = status;
    for (key, val) in headers {
        r.headers.insert(*key, val.parse().unwrap());
    }
    r
}
fn token_auth() -> Auth {
    Auth::new(1.into(), MemoryVault::new(Ok(FIXTURE.as_bytes().to_vec())))
}
fn issue(n: u32) -> github::GithubItem {
    github::parse(&format!("https://github.com/o/r/issues/{n}")).unwrap()
}
fn node(n: u32) -> Value {
    json!({"__typename":"Issue","id":format!("N{n}"),"number":n,"repository":{"nameWithOwner":"o/r"},"title":"Issue","state":"OPEN","updatedAt":"2026-11-29T00:00:00Z","author":{"login":"octo"},"comments":{"nodes":[]}})
}
#[tokio::test]
async fn linked_reads_batch_120_without_cross_item_or_unbounded_results() {
    let numbers = (1..=120).collect::<Vec<_>>();
    let fake = Fake::loaded(numbers.chunks(50).map(|ns| {
        reply(json!({"data":{"nodes":ns.iter().copied().map(node).collect::<Vec<_>>()}}))
    }));
    let mut api = Api::new(fake.clone());
    let token = token_auth().token().await.unwrap();
    let items = numbers
        .iter()
        .map(|&n| (issue(n), format!("N{n}")))
        .collect::<Vec<_>>();
    let refs = items
        .iter()
        .map(|(i, id)| (i, Some(id.as_str())))
        .collect::<Vec<_>>();
    assert!(matches!(
        api.linked(&token, &refs).await,
        Err(Error::Invalid)
    ));
    for batch in refs.chunks(50) {
        assert_eq!(api.linked(&token, batch).await.unwrap().len(), batch.len());
    }
    let calls = fake.calls.lock().unwrap();
    assert_eq!(
        calls
            .iter()
            .map(|c| c.body["variables"]["ids"].as_array().unwrap().len())
            .collect::<Vec<_>>(),
        [50, 50, 20]
    );
    assert!(calls
        .iter()
        .all(|c| c.path == "/graphql" && c.authenticated));
}
#[tokio::test]
async fn unknown_nodes_share_alias_lookup_and_refuse_mismatched_repository() {
    let mut wrong = node(1);
    wrong["repository"]["nameWithOwner"] = json!("private/other");
    let fake = Fake::loaded([
        reply(json!({"data":{"r0":{"item":{"id":"N1"}},"r1":{"item":null}}})),
        reply(json!({"data":{"nodes":[wrong]}})),
    ]);
    let mut api = Api::new(fake.clone());
    let token = token_auth().token().await.unwrap();
    assert!(matches!(
        api.linked(&token, &[(&issue(1), None), (&issue(2), None)])
            .await,
        Err(Error::Invalid)
    ));
    let calls = fake.calls.lock().unwrap();
    assert!(calls[0].body["query"]
        .as_str()
        .unwrap()
        .contains("r1:repository"));
    assert_eq!(calls[1].body["variables"]["ids"], json!(["N1"]));
}
#[tokio::test]
async fn conditional_notifications_and_poll_interval() {
    let fake = Fake::loaded([
        status(304, &[("x-poll-interval", "120")]),
        status(304, &[("x-poll-interval", "1")]),
    ]);
    let mut api = Api::new(fake.clone());
    let token = token_auth().token().await.unwrap();
    let r = api
        .notifications(
            &token,
            Some("Sun, 29 Nov 2026 00:00:00 GMT"),
            Some("\"one\""),
            1,
        )
        .await
        .unwrap();
    assert!(r.unchanged && r.items.is_empty());
    assert_eq!(r.poll_s, 120);
    assert_eq!(
        api.notifications(&token, None, None, 2)
            .await
            .unwrap()
            .poll_s,
        60
    );
    let c = fake.calls.lock().unwrap();
    assert_eq!(c[0].headers["if-none-match"], "\"one\"");
    assert!(c[0].headers.contains_key("if-modified-since"));
    assert!(c[1].headers.is_empty());
}
#[tokio::test]
async fn rate_stop_prevents_transport_until_reset() {
    let mut user = reply(json!({"id":1,"login":"octo"}));
    user.headers
        .insert("x-ratelimit-limit", "5000".parse().unwrap());
    user.headers
        .insert("x-ratelimit-remaining", "499".parse().unwrap());
    let fake = Fake::loaded([
        user,
        status(403, &[("retry-after", "4"), ("x-ratelimit-reset", "10")]),
        status(401, &[]),
    ]);
    let mut api = Api::new(fake.clone());
    api.clock = || 1000;
    let token = token_auth().token().await.unwrap();
    api.user(&token).await.unwrap();
    assert!(api.rate.slow());
    for _ in 0..2 {
        assert!(matches!(api.user(&token).await, Err(Error::Rate(10_000))));
    }
    assert_eq!(fake.calls.lock().unwrap().len(), 2);
    api.clock = || 10_000;
    assert!(matches!(api.user(&token).await, Err(Error::SignedOut)));
}
#[tokio::test]
async fn malformed_oversized_redirect_and_foreign_subject_are_refused() {
    let mut bad = reply(Value::Null);
    bad.body = Zeroizing::new(b"{".to_vec());
    let mut large = reply(Value::Null);
    large.body = Zeroizing::new(vec![0; MAX_RESPONSE + 1]);
    let foreign = reply(
        json!([{"id":"3","reason":"mention","updated_at":"2026-11-29T00:00:00Z","repository":{"full_name":"o/r"},"subject":{"url":"https://elsewhere.test/repos/o/r/issues/1","title":"Title","type":"Issue"}}]),
    );
    let fake = Fake::loaded([
        bad,
        large,
        status(302, &[("location", "https://elsewhere.test/")]),
        foreign,
    ]);
    let mut api = Api::new(fake);
    let token = token_auth().token().await.unwrap();
    for _ in 0..3 {
        assert!(matches!(api.user(&token).await, Err(Error::Invalid)));
    }
    assert!(matches!(
        api.notifications(&token, None, None, 1).await,
        Err(Error::Invalid)
    ));
}
#[test]
fn shared_dns_refuses_mixed_private_and_overlong_answers() {
    use zephium_public_fetch::guard::public_addresses;
    for ips in [
        vec![],
        vec!["127.0.0.1:443"],
        vec!["1.1.1.1:443", "10.0.0.1:443"],
        vec!["1.1.1.1:443"; 33],
    ] {
        assert!(public_addresses(ips.iter().map(|s| s.parse().unwrap())).is_err());
    }
}
#[tokio::test]
async fn background_failures_memoized_and_import_requires_person() {
    for error in [
        VaultError::AwaitingApproval,
        VaultError::Inaccessible,
        VaultError::Missing,
    ] {
        let v = MemoryVault::new(Err(error));
        let mut auth = Auth::new(1.into(), v.clone());
        for _ in 0..4 {
            assert!(matches!(auth.token().await,Err(Error::Vault(e)) if e==error));
        }
        assert_eq!(v.reads.load(Ordering::Relaxed), 1);
        let mut api = Api::new(Fake::loaded([]));
        assert!(matches!(
            auth.import_gh(&mut api, std::path::Path::new("absent"), false, None)
                .await,
            Err(Error::Forbidden)
        ));
    }
    for bad in [
        "short",
        "ghx_000000000000000000",
        "ghp_bad\n000000000000000",
        &format!("ghp_{}", "a".repeat(252)),
    ] {
        assert!(matches!(
            Auth::new(1.into(), MemoryVault::new(Ok(bad.as_bytes().to_vec())))
                .token()
                .await,
            Err(Error::Invalid)
        ));
    }
}
#[tokio::test(start_paused = true)]
async fn device_flow_spacing_slowdown_scope_and_vault_settlement() {
    let start = json!({"device_code":"private-code","user_code":"ABCD-EFGH","verification_uri":auth::VERIFICATION_PAGE,"expires_in":60,"interval":5});
    let fake = Fake::loaded([
        reply(start),
        reply(json!({"error":"slow_down"})),
        reply(json!({"access_token":FIXTURE,"token_type":"bearer"})),
        reply(json!({"login":"octo","id":1})),
    ]);
    let mut api = Api::new(fake.clone());
    let v = MemoryVault::new(Err(VaultError::Missing));
    let mut auth = Auth::new(1.into(), v.clone());
    let mut flow = DeviceFlow::start(&mut api, "client").await.unwrap();
    assert_eq!(flow.user_code, "ABCD-EFGH");
    for secs in [0, 5, 9] {
        tokio::time::advance(Duration::from_secs(secs)).await;
        assert!(matches!(
            flow.poll(&mut api, &mut auth, None).await,
            Err(Error::Pending)
        ));
    }
    tokio::time::advance(Duration::from_secs(1)).await;
    assert_eq!(
        flow.poll(&mut api, &mut auth, None).await.unwrap().login,
        "octo"
    );
    assert_eq!(v.reads.load(Ordering::Relaxed), 0);
    assert_eq!(auth.token().await.unwrap().as_str(), FIXTURE);
    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[0].body, json!({"scope":"repo","client_id":"client"}));
    assert_eq!(calls[1].path, "/login/oauth/access_token");
    assert!(calls[..3].iter().all(|c| !c.authenticated));
    assert_eq!(calls[3].path, "/user");
}
#[tokio::test(start_paused = true)]
async fn device_refuses_foreign_verification_uri_expiration_and_denial() {
    for scenario in ["foreign", "expired", "declined"] {
        let url = if scenario == "foreign" {
            "https://elsewhere.test/"
        } else {
            auth::VERIFICATION_PAGE
        };
        let fake = Fake::loaded([
            reply(
                json!({"device_code":"secret","user_code":"1234","verification_uri":url,"expires_in":10,"interval":1}),
            ),
            reply(json!({"error":"access_denied"})),
        ]);
        let mut api = Api::new(fake.clone());
        let start = DeviceFlow::start(&mut api, "client").await;
        if scenario == "foreign" {
            assert!(matches!(start, Err(Error::Invalid)));
            continue;
        }
        let mut flow = start.unwrap();
        tokio::time::advance(Duration::from_secs(if scenario == "expired" {
            10
        } else {
            1
        }))
        .await;
        let e = flow
            .poll(&mut api, &mut token_auth(), None)
            .await
            .err()
            .unwrap();
        assert_eq!(
            e,
            if scenario == "expired" {
                Error::Expired
            } else {
                Error::Declined
            }
        );
        assert!(matches!(
            flow.poll(&mut api, &mut token_auth(), None).await,
            Err(Error::Expired)
        ));
    }
}
#[tokio::test]
async fn issue_writes_are_fixed_and_pr_state_is_refused() {
    let mut comment = reply(json!({"id":12,"body":"hello"}));
    comment.status = 201;
    let fake = Fake::loaded([
        reply(json!({"number":7,"title":"renamed"})),
        reply(json!({"number":7,"state":"closed","state_reason":"completed"})),
        reply(json!({"number":7,"state":"closed","state_reason":"not_planned"})),
        comment,
    ]);
    let mut api = Api::new(fake.clone());
    let token = token_auth().token().await.unwrap();
    let mut item = issue(7);
    for write in [
        Write::Title("renamed"),
        Write::State(IssueState::Completed),
        Write::State(IssueState::NotPlanned),
        Write::Comment("hello"),
    ] {
        api.write(&token, &item, write).await.unwrap();
    }
    item.kind = github::GithubKind::Pull;
    assert_eq!(
        api.write(&token, &item, Write::State(IssueState::Open))
            .await,
        Err(Error::Invalid)
    );
    item.owner = "../user".into();
    assert_eq!(
        api.write(&token, &item, Write::Comment("bad")).await,
        Err(Error::Invalid)
    );
    let c = fake.calls.lock().unwrap();
    assert_eq!(c.len(), 4);
    assert_eq!(c[0].method, Method::PATCH);
    assert_eq!(
        c[1].body,
        json!({"state":"closed","state_reason":"completed"})
    );
    assert_eq!(c[2].body["state_reason"], "not_planned");
    assert_eq!(c[3].path, "/repos/o/r/issues/7/comments");
}

#[tokio::test]
async fn auth_errors_and_logs_do_not_disclose_token() {
    struct Capture(Mutex<String>);
    impl log::Log for Capture {
        fn enabled(&self, _: &log::Metadata<'_>) -> bool {
            true
        }
        fn log(&self, record: &log::Record<'_>) {
            use std::fmt::Write;
            writeln!(&mut *self.0.lock().unwrap(), "{}", record.args()).unwrap();
        }
        fn flush(&self) {}
    }
    static CAPTURE: Capture = Capture(Mutex::new(String::new()));
    log::set_logger(&CAPTURE).unwrap();
    log::set_max_level(log::LevelFilter::Trace);
    let mut api = Api::new(Fake::loaded([
        reply(json!({"login":FIXTURE,"id":1})),
        status(401, &[]),
    ]));
    let token = token_auth().token().await.unwrap();
    for _ in 0..2 {
        let e = api.user(&token).await.err().unwrap();
        assert!(!format!("{e:?}").contains(FIXTURE));
    }
    let logs = CAPTURE.0.lock().unwrap();
    assert!(!logs.contains(FIXTURE));
    assert!(!logs.contains("https://"));
}

#[tokio::test]
async fn public_broker_resolver_refuses_oauth_and_other_hosts_before_lookup() {
    use reqwest::dns::Resolve;
    let resolver = transport::GithubResolver::api();
    for host in ["github.com", "api.github.com.example", "localhost"] {
        assert!(resolver.resolve(host.parse().unwrap()).await.is_err());
    }
}

#[tokio::test]
async fn merge_preview_and_confirmed_merge_bind_the_expected_head() {
    let sha = "a".repeat(40);
    let fake = Fake::loaded([
        reply(
            json!({"state":"open","draft":false,"title":"Feature","number":1,"base":{"repo":{"full_name":"o/r"},"ref":"main"},"head":{"sha":sha}}),
        ),
        reply(json!({"merged":true})),
        status(205, &[]),
    ]);
    let mut api = Api::new(fake.clone());
    let token = token_auth().token().await.unwrap();
    let mut item = issue(1);
    assert!(matches!(
        api.pull_preview(&token, &item).await,
        Err(Error::Invalid)
    ));
    item.kind = github::GithubKind::Pull;
    let preview = api.pull_preview(&token, &item).await.unwrap();
    assert_eq!(preview.base, "main");
    assert_eq!(preview.title, "Feature");
    api.merge_confirmed(&token, &item, api::MergeMethod::Squash, &preview.head)
        .await
        .unwrap();
    assert_eq!(
        api.mark_read(&token, "123/../../user").await,
        Err(Error::Invalid)
    );
    api.mark_read(&token, "123").await.unwrap();
    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls[1].path, "/repos/o/r/pulls/1/merge");
    assert_eq!(calls[1].method, Method::PUT);
    assert_eq!(calls[1].body, json!({"sha":sha,"merge_method":"squash"}));
    assert_eq!(calls[2].path, "/notifications/threads/123");
}

#[tokio::test]
async fn malformed_graphql_root_and_decoded_token_echo_are_refused() {
    let mut echo = node(1);
    echo["title"] = json!(format!("Echo {FIXTURE}"));
    let fake = Fake::loaded([reply(json!([])), reply(json!({"data":{"nodes":[echo]}}))]);
    let mut api = Api::new(fake.clone());
    let token = token_auth().token().await.unwrap();
    for _ in 0..2 {
        assert!(matches!(
            api.linked(&token, &[(&issue(1), Some("N1"))]).await,
            Err(Error::Invalid)
        ));
    }
    let unresolved = api
        .linked(&token, &[(&issue(u32::MAX), None)])
        .await
        .unwrap();
    assert!(unresolved[0].is_none());
    assert_eq!(fake.calls.lock().unwrap().len(), 2);
}
