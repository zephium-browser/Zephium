use std::{
    sync::{atomic::Ordering, Arc},
    time::{Duration, Instant},
};

use super::server::{ok, redirect, response, Reply, Server};
use crate::fixture::Fixture;
use crate::{
    Expect, PublicReader, ReadRefusal, ReadRequest, ReaderLimits, SizeLimit, MAX_RASTER_BYTES,
};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0";
const ICO: &[u8] = b"\0\0\x01\0\x01\0\x10\x10\0\0\x01\0\x20\0";
const JPEG: &[u8] = b"\xff\xd8\xff\xe0\0\x10JFIF\0";

fn reader() -> PublicReader {
    PublicReader::fixture(
        ReaderLimits {
            connect_timeout: Duration::from_secs(3),
            first_byte_timeout: Duration::from_secs(3),
            max_duration: Duration::from_secs(8),
            ..ReaderLimits::default()
        },
        Arc::new(Fixture::default()),
    )
}

fn raster(url: url::Url, max_bytes: usize) -> ReadRequest {
    ReadRequest {
        url,
        expect: Expect::Raster,
        max_bytes,
        deadline: Instant::now() + Duration::from_secs(8),
    }
}

#[tokio::test]
async fn a_raster_is_read_by_its_own_bytes_with_only_the_product_headers() {
    let server = Server::start(|seen| match seen.path() {
        "/icon.png" => Reply::Keep(response(
            "200 OK",
            &[("Content-Type", "image/png"), ("Set-Cookie", "id=secret")],
            PNG,
        )),
        "/favicon.ico" => ok("application/octet-stream", ICO),
        "/hop" => Reply::Keep(response(
            "302 Found",
            &[("Location", "/untyped"), ("Set-Cookie", "hop=1")],
            b"",
        )),
        "/untyped" => Reply::Keep(response("200 OK", &[], JPEG)),
        _ => ok("text/plain", b"no"),
    });
    let reader = reader();
    let session = reader.session();
    let png = session
        .read(raster(server.url("/icon.png"), 1024))
        .await
        .unwrap();
    assert_eq!(
        (png.media_type.as_deref(), png.bytes.as_slice()),
        (Some("image/png"), PNG)
    );
    let ico = session
        .read(raster(server.url("/favicon.ico"), 1024))
        .await
        .unwrap();
    assert_eq!(ico.bytes, ICO);
    let hopped = session
        .read(raster(server.url("/hop"), 1024))
        .await
        .unwrap();
    assert_eq!((hopped.hops, hopped.bytes.as_slice()), (1, JPEG));
    let seen = server.seen();
    assert_eq!(seen.len(), 4);
    for request in seen {
        assert!(request
            .header("accept")
            .is_some_and(|accept| accept.starts_with("image/png,") && !accept.contains("svg")));
        for header in ["cookie", "referer", "authorization", "origin"] {
            assert!(request.header(header).is_none(), "{header}");
        }
    }
}

#[tokio::test]
async fn a_vector_a_document_or_an_empty_body_is_never_a_raster() {
    let server = Server::start(|seen| match seen.path() {
        "/svg" => ok(
            "image/svg+xml",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
        ),
        "/svg-as-png" => ok("image/png", b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"),
        "/untyped-svg" => Reply::Keep(response("200 OK", &[], b"<svg/>")),
        "/page" => ok("text/html", PNG),
        "/html-as-png" => ok("image/png", b"<!doctype html><html></html>"),
        "/empty" => ok("image/png", b""),
        "/gzip" => ok("application/gzip", PNG),
        _ => ok("image/png", PNG),
    });
    let reader = reader();
    for path in [
        "/svg",
        "/svg-as-png",
        "/untyped-svg",
        "/page",
        "/html-as-png",
        "/empty",
        "/gzip",
    ] {
        assert_eq!(
            reader.read(raster(server.url(path), 1024)).await,
            Err(ReadRefusal::WrongContentType),
            "{path}"
        );
    }
    assert_eq!(reader.counters().refused(ReadRefusal::WrongContentType), 7);
}

#[tokio::test]
async fn a_raster_over_its_cap_is_refused_not_cut() {
    let mut large = PNG.to_vec();
    large.resize(MAX_RASTER_BYTES + 1, 0);
    let at_ceiling = large[..MAX_RASTER_BYTES].to_vec();
    let server = Server::start(move |seen| match seen.path() {
        "/large" => ok("image/png", &large),
        "/ceiling" => ok("image/png", &at_ceiling),
        _ => ok("image/png", &PNG[..20]),
    });
    let reader = reader();
    let too_large = Err(ReadRefusal::TooLarge(SizeLimit::Wire));
    assert_eq!(
        reader.read(raster(server.url("/small"), 19)).await,
        too_large
    );
    assert_eq!(
        reader
            .read(raster(server.url("/small"), 20))
            .await
            .map(|body| body.bytes.len()),
        Ok(20)
    );
    assert_eq!(
        reader.read(raster(server.url("/large"), usize::MAX)).await,
        too_large
    );
    assert_eq!(
        reader
            .read(raster(server.url("/ceiling"), usize::MAX))
            .await
            .map(|body| body.bytes.len()),
        Ok(MAX_RASTER_BYTES)
    );
    assert!(reader.read(raster(server.url("/small"), 0)).await.is_err());
}

#[tokio::test]
async fn a_raster_redirected_inward_or_named_inward_is_refused() {
    let server = Server::start(|seen| match seen.path() {
        "/to-private" => redirect("https://10.0.0.1/a.png"),
        "/to-loopback" => redirect("https://127.0.0.1/a.png"),
        "/to-localhost" => redirect("https://localhost/a.png"),
        "/to-credentials" => redirect("https://user:pw@images.example.com/a.png"),
        "/to-data" => redirect("data:image/png;base64,iVBORw0KGgo="),
        _ => ok("image/png", PNG),
    });
    let reader = reader();
    for path in [
        "/to-private",
        "/to-loopback",
        "/to-localhost",
        "/to-credentials",
        "/to-data",
    ] {
        assert_eq!(
            reader.read(raster(server.url(path), 1024)).await,
            Err(ReadRefusal::RedirectRefused),
            "{path}"
        );
    }
    let product = PublicReader::new(
        ReaderLimits::default(),
        crate::RouteSource::new(&tokio::runtime::Handle::current()),
    );
    for url in [
        server.url("/a.png").to_string(),
        "https://127.0.0.1/a.png".into(),
        "https://[::1]/a.png".into(),
        "https://192.168.1.4/a.png".into(),
        "https://localhost/a.png".into(),
        "https://user:pw@images.example.com/a.png".into(),
        "http://images.example.com/a.png".into(),
        "data:image/png;base64,iVBORw0KGgo=".into(),
    ] {
        assert_eq!(
            product
                .read(raster(url::Url::parse(&url).unwrap(), 1024))
                .await,
            Err(ReadRefusal::NotPublicHttps),
            "{url}"
        );
    }
    assert_eq!(server.connections.load(Ordering::Acquire), 5);
}
