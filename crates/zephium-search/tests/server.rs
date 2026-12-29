//! Only an invented in-memory session and a loopback listener.
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    sync::{mpsc, Arc},
    time::Duration,
};
use zephium_account::{AccountSettings, AccountToken, AccountVault, Service, VaultFault};
use zephium_search::{Access, Error, Kind, Mode, Request, Server, Source};

struct Local(String);
impl AccountSettings for Local {
    fn get(&self, key: &str) -> Option<String> {
        (key == "account.server").then(|| self.0.clone())
    }
    fn set(&self, _: String, _: String) -> bool {
        false
    }
}
impl AccountVault for Local {
    fn present(&self, origin: &str) -> Result<bool, VaultFault> {
        Ok(self.0 == origin)
    }
    fn load(&self, origin: &str) -> Result<AccountToken, VaultFault> {
        assert_eq!(self.0, origin);
        Ok(AccountToken::new("fixture".into()).unwrap())
    }
    fn store(&self, _: &str, _: &AccountToken) -> Result<(), VaultFault> {
        unreachable!()
    }
    fn clear(&self, _: &str) -> Result<(), VaultFault> {
        unreachable!()
    }
}

#[tokio::test]
async fn private_consent_precedes_dispatch_and_first_item_precedes_done() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let local = Arc::new(Local(format!("http://{}", listener.local_addr().unwrap())));
    let account = Service::new(local.clone(), local, "test", "1").unwrap();
    account.bearer().unwrap();
    let request = || Request {
        depth: zephium_search::Depth::Deeper,
        ..Request::new("Lume", Mode::Shopping)
    };
    let refused = Server(&account)
        .search(request(), Access::Private, |_| panic!())
        .await;
    assert!(matches!(refused, Err(Error::Refused)));
    let (sent, visible) = mpsc::channel();
    let server = std::thread::spawn(move || {
        let item = serde_json::json!({"id":"a","kind":"product","url":"https://example.org/a","site":{"name":"Lume"},"title":"Ash","facts":[],"keep":"session"});
        let page = serde_json::json!({"part":"product","items":[item],"more":"next"});
        for path in ["/v1/search", "/v1/search/more", "/v1/search/item"] {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut head).unwrap() > 0);
            }
            assert!(head.starts_with(&format!("POST {path} ")));
            assert!(head
                .to_lowercase()
                .contains("authorization: bearer fixture"));
            let count = head
                .to_lowercase()
                .lines()
                .find_map(|s| {
                    s.strip_prefix("content-length: ")
                        .map(|n| n.parse::<usize>().unwrap())
                })
                .unwrap();
            let mut body = vec![0; count];
            reader.read_exact(&mut body).unwrap();
            let data: serde_json::Value = serde_json::from_slice(&body).unwrap();
            let mut reply = |mime: &str, body: String| {
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nConnection: close\r\n\r\n{body}"
                )
                .unwrap()
            };
            match path {
                "/v1/search" => {
                    assert_eq!(data["mode"], "shopping");
                    reply("text/event-stream",format!("event: start\ndata: {{\"search\":\"s\",\"expect\":[\"product\"]}}\n\nevent: items\ndata: {page}\n\n"));
                    visible.recv_timeout(Duration::from_secs(5)).unwrap();
                    socket
                        .write_all(b"event: done\ndata: {\"cost\":{}}\n\n")
                        .unwrap();
                }
                "/v1/search/more" => {
                    assert_eq!(
                        data,
                        serde_json::json!({"search":"s","cursor":"next","part":"product"})
                    );
                    reply(
                        "application/json",
                        r#"{"part":"product","items":[],"more":null}"#.into(),
                    );
                }
                _ => {
                    assert_eq!(data["url"], item["url"]);
                    reply("application/json", item.to_string());
                }
            }
        }
    });
    let mut result = Server(&account)
        .search(request(), Access::PrivateWithConsent, |s| {
            if s.cost().is_none() && !s.hits().is_empty() {
                sent.send(()).unwrap();
            }
        })
        .await
        .unwrap();
    assert!(result.has_more(Kind::Product));
    Server(&account)
        .more(&mut result, Kind::Product)
        .await
        .unwrap();
    assert!(!result.has_more(Kind::Product));
    assert_eq!(Server(&account).item(&result, "a").await.unwrap().id, "a");
    server.join().unwrap();
}

#[tokio::test]
async fn configured_origin_requires_no_credentials_and_refuses_private_search() {
    use zephium_search::ConfiguredServer;
    assert!(ConfiguredServer::new("http://example.org").is_err());
    assert!(ConfiguredServer::new("https://user:password@example.org").is_err());
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let service =
        ConfiguredServer::new(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
    let request = || Request {
        depth: zephium_search::Depth::Deeper,
        ..Request::new("Lume", Mode::Shopping)
    };
    assert!(matches!(
        service
            .search(request(), Access::Private, |_| panic!())
            .await,
        Err(Error::Refused)
    ));
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(&socket);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            assert!(reader.read_line(&mut head).unwrap() > 0);
        }
        let head = head.to_lowercase();
        assert!(head.starts_with("post /v1/search "));
        assert!(!head.contains("authorization:") && !head.contains("cookie:"));
        let count = head
            .lines()
            .find_map(|s| s.strip_prefix("content-length: ")?.parse::<usize>().ok())
            .unwrap();
        reader.read_exact(&mut vec![0; count]).unwrap();
        socket
            .write_all(b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
            .unwrap();
    });
    let result = service
        .search(request(), Access::Ordinary, |_| panic!())
        .await;
    assert!(matches!(result, Err(Error::Refused)));
    server.join().unwrap();
}

#[tokio::test]
async fn sources_are_read_for_the_signed_in_account_and_an_old_service_offers_none() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let local = Arc::new(Local(format!("http://{}", listener.local_addr().unwrap())));
    let account = Service::new(local.clone(), local, "test", "1").unwrap();
    // Without the bearer nothing is asked for.
    let refused = Server(&account).offers().await;
    assert!(matches!(refused, Err(Error::Refused)));
    account.bearer().unwrap();
    let server = std::thread::spawn(move || {
        let body = r#"{"credit_units":"1000","credits_remaining":"412000","sources":[{"id":"products","parts":["product"],"units":"15000"}]}"#;
        for reply in [
            format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            ),
            "HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n".into(),
        ] {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut head).unwrap() > 0);
            }
            let head = head.to_lowercase();
            assert!(head.starts_with("get /v1/search/sources "));
            assert!(head.contains("authorization: bearer fixture"));
            socket.write_all(reply.as_bytes()).unwrap();
        }
    });
    let offers = Server(&account).offers().await.unwrap();
    assert_eq!(offers.left(), "412");
    assert_eq!(
        offers.price(zephium_search::Extra::Products).as_deref(),
        Some("15")
    );
    let none = Server(&account).offers().await;
    assert!(matches!(none, Err(Error::Unavailable)));
    server.join().unwrap();
}
