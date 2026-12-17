//! Fixed-origin public GETs. The checked DNS addresses reach the connector;
//! ambient proxies, redirects, cookies and provider credentials are not admitted.
use super::{Failure, Request};
use reqwest::{redirect::Policy, Client};
use std::{sync::Arc, time::Duration};
use zephium_github::transport::GithubResolver;
const HOST: &str = "api.github.com";
const LIMIT: usize = 60 * 1024;
fn client(resolver: Arc<dyn reqwest::dns::Resolve>) -> Result<Client, Failure> {
    Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .dns_resolver(resolver)
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .user_agent("Zephium-Work-GitHub-CLI")
        .build()
        .map_err(|_| Failure::Failed)
}
pub(super) async fn get(request: &Request) -> Result<Vec<u8>, Failure> {
    let client = client(Arc::new(GithubResolver::api()))?;
    receive(
        client
            .get(format!("https://{HOST}{}", request.endpoint()))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .await
            .map_err(|_| Failure::Failed)?,
    )
    .await
}
async fn receive(mut response: reqwest::Response) -> Result<Vec<u8>, Failure> {
    if response.status() != reqwest::StatusCode::OK
        || response
            .content_length()
            .is_some_and(|length| length > LIMIT as u64)
        || response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_none_or(|value| value.split(';').next() != Some("application/json"))
    {
        return Err(Failure::Failed);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Failed)? {
        if bytes.len() + chunk.len() > LIMIT {
            return Err(Failure::Limit);
        }
        bytes.extend_from_slice(&chunk);
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| Failure::Failed)?;
    if zephium_agentic::contains_recognized_secret(text) {
        return Err(Failure::Sensitive);
    }
    // Scan decoded JSON too, before clipping or discarding fields. Escaped
    // recognizable token/key shapes must not reach either child or model.
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| Failure::Failed)?;
    let normalized = serde_json::to_vec(&value).map_err(|_| Failure::Failed)?;
    if zephium_agentic::contains_recognized_secret(
        std::str::from_utf8(&normalized).map_err(|_| Failure::Failed)?,
    ) {
        return Err(Failure::Sensitive);
    }
    Ok(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddr;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    async fn response(status: &str, headers: &str, body: &[u8]) -> reqwest::Response {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let reply=format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{headers}Connection: close\r\n\r\n",body.len()).into_bytes().into_iter().chain(body.iter().copied()).collect::<Vec<_>>();
        let server = async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request).await.unwrap();
            stream.write_all(&reply).await.unwrap();
        };
        let client = client(Arc::new(GithubResolver::api())).unwrap();
        let read = client.get(format!("http://127.0.0.1:{port}/inert")).send();
        let (_, response) = tokio::join!(server, read);
        response.unwrap()
    }
    #[tokio::test]
    async fn public_fetch_refuses_redirects_oversized_and_escaped_credentials() {
        let other = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let header = format!(
            "Location: http://127.0.0.1:{}/private\r\n",
            other.local_addr().unwrap().port()
        );
        assert!(receive(response("302 Found", &header, b"{}").await)
            .await
            .is_err());
        assert!(
            tokio::time::timeout(Duration::from_millis(30), other.accept())
                .await
                .is_err()
        );
        assert!(
            receive(response("200 OK", "", &vec![b'x'; LIMIT + 1]).await)
                .await
                .is_err()
        );
        assert!(matches!(
            receive(response("200 OK", "", br#"{"body":"\u0067hp_inertFixtureToken"}"#).await)
                .await,
            Err(Failure::Sensitive)
        ));
        assert_eq!(
            receive(response("200 OK", "", br#"{"body":"Public fixture"}"#).await)
                .await
                .unwrap(),
            br#"{"body":"Public fixture"}"#
        );
    }
    struct InertResolver(SocketAddr);
    impl reqwest::dns::Resolve for InertResolver {
        fn resolve(&self, _: reqwest::dns::Name) -> reqwest::dns::Resolving {
            let address = self.0;
            Box::pin(async move { Ok(Box::new(std::iter::once(address)) as reqwest::dns::Addrs) })
        }
    }
    #[test]
    fn inherited_proxy_cannot_redirect_the_broker_connection() {
        const CHILD: &str = "ZEPHIUM_PROXY_TEST_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let proxy_url = format!("http://{}", proxy.local_addr().unwrap());
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            for name in [
                "HTTP_PROXY",
                "HTTPS_PROXY",
                "ALL_PROXY",
                "http_proxy",
                "https_proxy",
                "all_proxy",
            ] {
                child.env(name, &proxy_url);
            }
            let status = child
                .args(["--exact", "work_connections::github_broker::fetch::tests::inherited_proxy_cannot_redirect_the_broker_connection"])
                .env(CHILD, "1")
                .env("NO_PROXY", "")
                .env("no_proxy", "")
                .status()
                .unwrap();
            assert!(status.success());
            proxy.set_nonblocking(true).unwrap();
            assert_eq!(
                proxy.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
            return;
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let target = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let client=client(Arc::new(InertResolver(target.local_addr().unwrap()))).unwrap();
            let read=client.get(format!("http://api.github.com:{}/inert",target.local_addr().unwrap().port())).send();
            let server=async {let (mut stream,_)=target.accept().await.unwrap();let mut bytes=[0;4096];let _=stream.read(&mut bytes).await.unwrap();stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").await.unwrap();};
            let (_,response)=tokio::time::timeout(Duration::from_secs(2),async{tokio::join!(server,read)}).await.unwrap();
            assert!(response.unwrap().status().is_success());
        });
    }
}
