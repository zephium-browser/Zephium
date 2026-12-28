//! A plain connection to one host, the way the app reaches everything else, for
//! the socket that is not an HTTP request.

use std::io::{self, ErrorKind};

use base64::prelude::{Engine as _, BASE64_STANDARD};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use zeroize::Zeroizing;

use crate::route::Route;

const MAX_REPLY_BYTES: usize = 8 * 1024;

/// Connects to `host:port` straight or through the proxy. TLS, where it is
/// wanted, starts on the returned stream and ends at `host`.
pub async fn connect(host: String, port: u16) -> io::Result<TcpStream> {
    let url = url::Url::parse(&format!("https://{host}:{port}/"))
        .map_err(|_| io::Error::from(ErrorKind::InvalidInput))?;
    let route = crate::source::app_route(&url);
    let stream = open(&route, &host, port).await?;
    stream.set_nodelay(true)?;
    Ok(stream)
}

async fn open(route: &Route, host: &str, port: u16) -> io::Result<TcpStream> {
    match route {
        Route::Http {
            host: proxy,
            port: at,
        } => {
            let mut stream = TcpStream::connect((proxy.as_str(), *at)).await?;
            through_http(&mut stream, host, port, route).await?;
            Ok(stream)
        }
        Route::Socks {
            host: proxy,
            port: at,
        } => {
            let mut stream = TcpStream::connect((proxy.as_str(), *at)).await?;
            through_socks(&mut stream, host, port).await?;
            Ok(stream)
        }
        // Zephium's own service: a setting that can't be followed doesn't
        // stand in the way.
        Route::Direct | Route::System(_) | Route::Unsupported => {
            TcpStream::connect((host, port)).await
        }
    }
}

fn refused() -> io::Error {
    io::Error::new(ErrorKind::ConnectionRefused, "the proxy refused")
}

async fn through_http(
    stream: &mut TcpStream,
    host: &str,
    port: u16,
    route: &Route,
) -> io::Result<()> {
    let mut request = Zeroizing::new(format!(
        "CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n"
    ));
    if let Some(credentials) = route
        .proxy_url()
        .and_then(|p| crate::sign_in::for_proxy(&p))
    {
        let pair = Zeroizing::new(format!(
            "{}:{}",
            credentials.username(),
            credentials.password()
        ));
        let encoded = Zeroizing::new(BASE64_STANDARD.encode(pair.as_bytes()));
        request.push_str("Proxy-Authorization: Basic ");
        request.push_str(&encoded);
        request.push_str("\r\n");
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes()).await?;
    // One byte at a time, so nothing past the reply is taken from the tunnel.
    let mut reply = Vec::new();
    while !reply.ends_with(b"\r\n\r\n") {
        if reply.len() >= MAX_REPLY_BYTES {
            return Err(refused());
        }
        reply.push(stream.read_u8().await?);
    }
    let status = reply.split(|&byte| byte == b' ').nth(1);
    (reply.starts_with(b"HTTP/1.") && status == Some(b"200"))
        .then_some(())
        .ok_or_else(refused)
}

/// SOCKS 5 without a sign-in; the proxy looks the name up.
async fn through_socks(stream: &mut TcpStream, host: &str, port: u16) -> io::Result<()> {
    let length = u8::try_from(host.len()).map_err(|_| refused())?;
    stream.write_all(&[5, 1, 0]).await?;
    let mut choice = [0; 2];
    stream.read_exact(&mut choice).await?;
    if choice != [5, 0] {
        return Err(refused());
    }
    let mut request = vec![5, 1, 0, 3, length];
    request.extend_from_slice(host.as_bytes());
    request.extend_from_slice(&port.to_be_bytes());
    stream.write_all(&request).await?;
    let mut head = [0; 4];
    stream.read_exact(&mut head).await?;
    if head[..2] != [5, 0] {
        return Err(refused());
    }
    let address = match head[3] {
        1 => 4,
        4 => 16,
        3 => usize::from(stream.read_u8().await?),
        _ => return Err(refused()),
    };
    let mut bound = vec![0; address + 2];
    stream.read_exact(&mut bound).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn server() -> (tokio::net::TcpListener, u16) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        (listener, port)
    }

    #[tokio::test]
    async fn the_socket_asks_the_proxy_for_the_host_and_leaves_the_tunnel_alone() {
        let (proxy, port) = server().await;
        let heard = tokio::spawn(async move {
            let (mut stream, _) = proxy.accept().await.unwrap();
            let mut heard = Vec::new();
            while !heard.ends_with(b"\r\n\r\n") {
                heard.push(stream.read_u8().await.unwrap());
            }
            stream
                .write_all(b"HTTP/1.1 200 Connection established\r\n\r\nafter")
                .await
                .unwrap();
            String::from_utf8(heard).unwrap()
        });
        let route = Route::Http {
            host: "127.0.0.1".into(),
            port,
        };
        let mut tunnel = open(&route, "words.test", 443).await.unwrap();
        assert!(heard
            .await
            .unwrap()
            .starts_with("CONNECT words.test:443 HTTP/1.1\r\n"));
        let mut after = [0; 5];
        tunnel.read_exact(&mut after).await.unwrap();
        assert_eq!(&after, b"after");
    }

    #[tokio::test]
    async fn a_proxy_that_asks_first_opens_no_tunnel() {
        let (proxy, port) = server().await;
        tokio::spawn(async move {
            let (mut stream, _) = proxy.accept().await.unwrap();
            let mut request = [0; 512];
            let _ = stream.read(&mut request).await;
            let _ = stream
                .write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n")
                .await;
        });
        let route = Route::Http {
            host: "127.0.0.1".into(),
            port,
        };
        assert!(open(&route, "words.test", 443).await.is_err());
    }
}
