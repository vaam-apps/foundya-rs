//! The page reader against a local test server on loopback (no network), and the address rule in every range.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test that cannot set up should panic"
)]

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;

use super::*;
use crate::html::{decode_entities, html_to_text};

fn ip(text: &str) -> IpAddr {
    text.parse().expect("an address")
}

#[test]
fn every_refused_range_of_v4_is_refused_and_its_neighbours_are_not() {
    let refused = [
        "0.0.0.0",
        "0.255.255.255",
        "10.0.0.1",
        "10.255.255.255",
        "100.64.0.1",
        "100.127.255.255",
        "100.100.100.200",
        "127.0.0.1",
        "127.255.255.254",
        "169.254.0.1",
        "169.254.169.254",
        "172.16.0.1",
        "172.31.255.255",
        "192.0.0.1",
        "192.0.2.7",
        "192.168.0.1",
        "192.168.255.255",
        "198.18.0.1",
        "198.19.255.255",
        "198.51.100.9",
        "203.0.113.9",
        "224.0.0.1",
        "239.255.255.250",
        "240.0.0.1",
        "255.255.255.255",
        "168.63.129.16",
    ];
    for text in refused {
        assert!(refusal(ip(text)).is_some(), "{text} must be refused");
    }
    let allowed = [
        "1.1.1.1",
        "8.8.8.8",
        "9.255.255.255",
        "11.0.0.1",
        "100.63.255.255",
        "100.128.0.1",
        "126.255.255.255",
        "128.0.0.1",
        "169.253.255.255",
        "169.255.0.1",
        "172.15.255.255",
        "172.32.0.1",
        "192.167.255.255",
        "192.169.0.1",
        "198.17.255.255",
        "198.20.0.1",
        "168.63.129.15",
        "168.63.129.17",
        "223.255.255.255",
        "93.184.216.34",
    ];
    for text in allowed {
        assert!(refusal(ip(text)).is_none(), "{text} must be allowed");
    }
}

#[test]
fn every_refused_range_of_v6_is_refused_and_a_public_one_is_not() {
    let refused = [
        "::",
        "::1",
        "fe80::1",
        "febf::1",
        "fec0::1",
        "fc00::1",
        "fd00:ec2::254",
        "fdff::1",
        "ff02::1",
        "ff00::",
        "100::1",
        "2001::1",
        "2001:0:4136:e378:8000:63bf:3fff:fdd2",
        "2001:db8::1",
        "3fff::1",
        "3fff:fff::1",
        "2001:2::1",
        "2001:10::1",
        "2001:1f::1",
        "2001:20::1",
        "2001:2f::1",
        "5f00::1",
        // A v4 inside a v6, in each form: mapped, compatible, translated, NAT64 and 6to4.
        "::ffff:127.0.0.1",
        "::ffff:7f00:1",
        "::ffff:10.1.2.3",
        "::ffff:169.254.169.254",
        "::127.0.0.1",
        "::10.0.0.1",
        "::8.8.8.8",
        "::ffff:0:127.0.0.1",
        "64:ff9b::7f00:1",
        "64:ff9b::a9fe:a9fe",
        "64:ff9b:1::1",
        "2002:7f00:1::1",
        "2002:a9fe:a9fe::1",
        "2002:0a00:0001::1",
    ];
    for text in refused {
        assert!(refusal(ip(text)).is_some(), "{text} must be refused");
    }
    let allowed = [
        "2606:4700:4700::1111",
        "2001:4860:4860::8888",
        "2a00:1450:4007::200e",
        "::ffff:8.8.8.8",
        "64:ff9b::808:808",
        "2002:0808:0808::1",
        "2001:1::1",
        "fbff::1",
        "fe7f::1",
        "3fff:1000::1",
        "2001:2:1::1",
        "2001:30::1",
        "5f01::1",
        "5eff::1",
    ];
    for text in allowed {
        assert!(refusal(ip(text)).is_none(), "{text} must be allowed");
    }
}

// --- the test server -----------------------------------------------------------------------

/// A server of a few fixed pages, with the request heads it saw and how many it served.
struct Server {
    port: u16,
    hits: Arc<AtomicUsize>,
    heads: Arc<tokio::sync::Mutex<Vec<String>>>,
}

impl Server {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let hits = Arc::new(AtomicUsize::new(0));
        let heads = Arc::new(tokio::sync::Mutex::new(Vec::new()));
        let (seen, kept) = (Arc::clone(&hits), Arc::clone(&heads));
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let (seen, kept) = (Arc::clone(&seen), Arc::clone(&kept));
                tokio::spawn(async move {
                    let mut head = Vec::new();
                    let mut byte = [0u8; 1];
                    while !head.ends_with(b"\r\n\r\n") {
                        if socket.read(&mut byte).await.unwrap_or(0) == 0 {
                            return;
                        }
                        head.push(byte[0]);
                    }
                    seen.fetch_add(1, Ordering::SeqCst);
                    let head = String::from_utf8_lossy(&head).into_owned();
                    let path = head.split_whitespace().nth(1).unwrap_or("/").to_owned();
                    kept.lock().await.push(head.clone());
                    if path.starts_with("/slow") {
                        tokio::time::sleep(Duration::from_secs(25)).await;
                    }
                    let answer = respond(&path, &head, port);
                    let _ = socket.write_all(&answer).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        Self { port, hits, heads }
    }

    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }
}

fn reply(status: &str, headers: &[(&str, &str)], body: &[u8]) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status}\r\nConnection: close\r\n");
    for (name, value) in headers {
        let _ = write!(out, "{name}: {value}\r\n");
    }
    let _ = write!(out, "Content-Length: {}\r\n\r\n", body.len());
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

fn respond(path: &str, head: &str, port: u16) -> Vec<u8> {
    let html = [("Content-Type", "text/html; charset=utf-8")];
    let route = path.split('?').next().unwrap_or(path);
    match route {
        // Two MiB of links: each would add the page's long address to the text.
        "/links" => reply("200 OK", &html, "<a href=x>y</a>".repeat(140_000).as_bytes()),
        "/slow" => reply("200 OK", &html, b"slow"),
        "/page" => reply(
            "200 OK",
            &html,
            "<!doctype html><html><head><title>A &amp; B page</title><style>p{color:red}</style>\
             <script>var secret = 'do not show';</script></head><body><h1>Hello</h1>\
             <p>First   paragraph with <b>bold</b> and &#233;&#xe9;&#x41;.</p><!-- hidden -->\
             <ul><li>one</li><li>two</li></ul>\
             <p>See <a href=\"/other?x=1#frag\">the other page</a> and <a href=\"mailto:a@b.c\">mail</a>.</p>\
             <noscript>enable scripts</noscript></body></html>"
                .as_bytes(),
        ),
        "/text" => reply("200 OK", &[("Content-Type", "text/plain")], b"  plain words \n"),
        "/json" => reply("200 OK", &[("Content-Type", "application/json")], b"{\"a\":1}"),
        "/png" => reply("200 OK", &[("Content-Type", "image/png")], b"\x89PNG"),
        "/pdf" | "/octets.pdf" | "/liar.pdf" | "/big.pdf" => {
            let bytes = match path {
                "/liar.pdf" => b"<html>sign in</html>".to_vec(),
                "/big.pdf" => [b"%PDF-1.4\n".to_vec(), vec![b' '; MAX_PDF_BYTES]].concat(),
                _ => b"%PDF-1.4 of a test".to_vec(),
            };
            let kind = if path == "/octets.pdf" {
                "application/octet-stream"
            } else {
                "application/pdf"
            };
            reply("200 OK", &[("Content-Type", kind)], &bytes)
        }
        "/bytes" => reply(
            "200 OK",
            &[("Content-Type", "application/octet-stream")],
            b"PK\x03\x04 a zip",
        ),
        "/gzip" => reply(
            "200 OK",
            &[("Content-Type", "text/html"), ("Content-Encoding", "br")],
            b"x",
        ),
        "/missing" => reply("404 Not Found", &html, b"nope"),
        "/big" => reply(
            "200 OK",
            &[("Content-Type", "text/plain")],
            &vec![b'a'; 4 << 20],
        ),
        "/empty-js" => reply(
            "200 OK",
            &html,
            b"<html><head><script>x</script></head><body></body></html>",
        ),
        "/redir-ok" => reply("302 Found", &[("Location", "/page")], b""),
        "/redir-metadata" => reply(
            "302 Found",
            &[("Location", "http://169.254.169.254/latest/meta-data/")],
            b"",
        ),
        "/redir-loopback-v6" => {
            let place = format!("http://[::1]:{port}/page");
            reply("302 Found", &[("Location", place.as_str())], b"")
        }
        "/redir-name-private" => {
            reply("302 Found", &[("Location", "http://inner.test/admin")], b"")
        }
        "/redir-mapped" => reply(
            "302 Found",
            &[("Location", "http://[::ffff:10.0.0.1]/")],
            b"",
        ),
        "/redir-svc" => reply(
            "302 Found",
            &[("Location", "http://foundya.aas-orchestrator.svc/")],
            b"",
        ),
        "/redir-file" => reply("302 Found", &[("Location", "file:///etc/passwd")], b""),
        "/redir-loop" => reply("302 Found", &[("Location", "/redir-loop")], b""),
        "/cookie-redirect" => reply(
            "302 Found",
            &[("Location", "/echo"), ("Set-Cookie", "sid=secret; Path=/")],
            b"",
        ),
        "/echo" => reply("200 OK", &[("Content-Type", "text/plain")], head.as_bytes()),
        _ => reply("404 Not Found", &html, b"unknown"),
    }
}

/// A resolver that answers from a table, and counts how often it was asked.
struct Table {
    names: HashMap<&'static str, Vec<IpAddr>>,
    asked: AtomicUsize,
    /// The hosts asked, as they were given.
    seen: tokio::sync::Mutex<Vec<String>>,
}

#[async_trait]
impl Resolve for Table {
    async fn resolve(&self, host: &str, port: u16) -> std::io::Result<Vec<SocketAddr>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.seen.lock().await.push(host.to_owned());
        self.names
            .get(host.trim_end_matches('.'))
            .map(|ips| ips.iter().map(|ip| SocketAddr::new(*ip, port)).collect())
            .ok_or_else(|| std::io::Error::other("no such name"))
    }
}

fn table(entries: &[(&'static str, &[&str])]) -> Arc<Table> {
    Arc::new(Table {
        names: entries
            .iter()
            .map(|(name, ips)| (*name, ips.iter().map(|text| ip(text)).collect()))
            .collect(),
        asked: AtomicUsize::new(0),
        seen: tokio::sync::Mutex::default(),
    })
}

/// A fetcher that may reach this computer's 127.0.0.1 (the test server) and nothing else it
/// would refuse.
fn lenient(resolver: Arc<Table>) -> Fetcher {
    let _ = rustls::crypto::ring::default_provider().install_default();
    Fetcher::with(resolver, Policy::default(), Exempt(vec![ip("127.0.0.1")]))
}

/// A fetcher with the rule as the app has it.
fn strict(resolver: Arc<Table>) -> Fetcher {
    let _ = rustls::crypto::ring::default_provider().install_default();
    Fetcher::with(resolver, Policy::default(), Exempt::default())
}

// --- the page ------------------------------------------------------------------------------

#[tokio::test]
async fn a_page_is_read_as_text_with_its_title_its_links_and_none_of_its_scripts() {
    let server = Server::start().await;
    let page = lenient(table(&[]))
        .fetch(&server.url("/page#top"), "t", 1)
        .await
        .expect("a page");
    assert_eq!(page.title.as_deref(), Some("A & B page"));
    assert_eq!(page.media_type, "text/html");
    assert_eq!(
        page.url.as_str(),
        server.url("/page"),
        "the fragment is dropped"
    );
    let text = &page.text;
    assert!(
        text.starts_with("Hello\n\nFirst paragraph with bold and \u{e9}\u{e9}A."),
        "{text}"
    );
    assert!(text.contains("\n- one\n- two"), "{text}");
    assert!(
        text.contains(&format!(
            "the other page (http://127.0.0.1:{}/other?x=1)",
            server.port
        )),
        "{text}"
    );
    assert!(!text.contains("mailto"), "only http links are kept: {text}");
    for gone in ["secret", "color:red", "hidden", "enable scripts", "<"] {
        assert!(!text.contains(gone), "{gone} in {text}");
    }
    assert!(!page.truncated);
}

#[tokio::test]
async fn plain_text_and_json_come_back_as_they_are() {
    let server = Server::start().await;
    let fetcher = lenient(table(&[]));
    let text = fetcher
        .fetch(&server.url("/text"), "t", 1)
        .await
        .expect("text");
    assert_eq!((text.text.as_str(), text.title), ("plain words", None));
    let json = fetcher
        .fetch(&server.url("/json"), "t", 1)
        .await
        .expect("json");
    assert_eq!(json.text, "{\"a\":1}");
    assert_eq!(json.media_type, "application/json");
}

#[tokio::test]
async fn a_redirect_is_followed_and_the_answer_names_both_addresses() {
    let server = Server::start().await;
    let fetcher = lenient(table(&[]));
    let page = fetcher
        .fetch(&server.url("/redir-ok"), "t", 1)
        .await
        .expect("page");
    assert_eq!(page.url.as_str(), server.url("/page"));
}

#[tokio::test]
async fn what_is_not_a_page_says_so() {
    let server = Server::start().await;
    let fetcher = lenient(table(&[]));
    let kind = |result: Result<Page, FetchError>| result.expect_err("an error");
    assert_eq!(
        kind(fetcher.fetch(&server.url("/png"), "t", 1).await),
        FetchError::NotText
    );
    assert_eq!(
        kind(fetcher.fetch(&server.url("/missing"), "t", 1).await),
        FetchError::Status(404)
    );
    assert_eq!(
        kind(fetcher.fetch(&server.url("/gzip"), "t", 1).await),
        FetchError::Encoded
    );
    assert_eq!(
        kind(fetcher.fetch(&server.url("/redir-loop"), "t", 1).await),
        FetchError::Redirects
    );
    let empty = fetcher
        .fetch(&server.url("/empty-js"), "t", 1)
        .await
        .expect("a page");
    assert!(empty.text.is_empty());
}

#[tokio::test]
async fn a_big_body_is_read_to_a_limit_and_the_text_is_cut_and_says_so() {
    let server = Server::start().await;
    let page = lenient(table(&[]))
        .fetch(&server.url("/big"), "t", 1)
        .await
        .expect("page");
    assert_eq!(page.text.chars().count(), MAX_TEXT_CHARS);
    assert!(page.truncated, "the cut is said");
}

// --- nothing of the person goes out --------------------------------------------------------

#[tokio::test]
async fn no_cookie_no_credential_and_no_header_of_the_person_goes_out_even_after_a_cookie_was_set()
{
    let server = Server::start().await;
    let page = lenient(table(&[]))
        .fetch(&server.url("/cookie-redirect"), "t", 1)
        .await
        .expect("the echo");
    let head = page.text.to_ascii_lowercase();
    for header in [
        "cookie",
        "authorization",
        "proxy-authorization",
        "referer",
        "origin",
    ] {
        assert!(!head.contains(&format!("{header}:")), "{header} in {head}");
    }
    assert!(head.contains("accept-encoding: identity"), "{head}");
    assert!(head.contains("user-agent: foundya/"), "{head}");
    assert!(head.starts_with("get /echo http/1.1"), "{head}");
}

// --- the address rule, end to end ----------------------------------------------------------

#[tokio::test]
async fn this_computer_is_refused_by_address_and_the_server_is_never_touched() {
    let server = Server::start().await;
    let fetcher = strict(table(&[("evil.test", &["127.0.0.1"])]));
    for address in [
        server.url("/page"),
        format!("http://[::1]:{}/page", server.port),
        format!("http://[::ffff:127.0.0.1]:{}/page", server.port),
        format!("http://[::ffff:7f00:1]:{}/page", server.port),
        // The forms an address is written in: all read as 127.0.0.1 by the URL parser.
        format!("http://2130706433:{}/page", server.port),
        format!("http://0x7f.1:{}/page", server.port),
        format!("http://127.1:{}/page", server.port),
        // A name that resolves there.
        format!("http://evil.test:{}/page", server.port),
        format!("http://EVIL.test.:{}/page", server.port),
    ] {
        let error = fetcher.fetch(&address, "t", 1).await.expect_err(&address);
        assert!(
            matches!(error, FetchError::Refused(_) | FetchError::NoAddress),
            "{address}: {error:?}"
        );
    }
    assert_eq!(server.hits(), 0, "the server saw no request");
}

#[tokio::test]
async fn names_of_a_cluster_or_a_private_network_are_refused_before_any_lookup() {
    // The table would answer a public address for each: only the shape of the name refuses them.
    let names = table(&[
        ("kubernetes", &["8.8.8.8"]),
        ("foundya.aas-orchestrator.svc", &["8.8.8.8"]),
        ("foundya.aas-orchestrator.svc.cluster.local", &["8.8.8.8"]),
        ("a.svc.example.com", &["8.8.8.8"]),
        ("printer.local", &["8.8.8.8"]),
        ("localhost", &["8.8.8.8"]),
        ("metadata.google.internal", &["8.8.8.8"]),
        ("db.corp.example", &["8.8.8.8"]),
    ]);
    let mut fetcher = strict(Arc::clone(&names));
    fetcher.policy.refuse_names = vec!["Corp.Example.".to_owned()];
    for name in [
        "kubernetes",
        "foundya.aas-orchestrator.svc",
        "foundya.aas-orchestrator.svc.",
        "FOUNDYA.aas-orchestrator.svc.cluster.local",
        "a.svc.example.com",
        "printer.local",
        "localhost",
        "metadata.google.internal",
        "db.corp.example",
        "corp.example",
    ] {
        let error = fetcher
            .fetch(&format!("http://{name}/"), "t", 1)
            .await
            .expect_err(name);
        assert!(matches!(error, FetchError::Refused(_)), "{name}: {error:?}");
    }
    assert_eq!(
        names.asked.load(Ordering::SeqCst),
        0,
        "no name was looked up"
    );
    // A public name next to those is not refused by its shape.
    assert_eq!(fetcher.policy.name("example.com"), None);
    assert_eq!(fetcher.policy.name("corp.example.org"), None);
}

#[tokio::test]
async fn the_extra_ranges_of_a_deployment_are_refused_and_so_is_the_v4_a_v6_carries() {
    let server = Server::start().await;
    let policy = Policy {
        refuse_ranges: vec![
            Cidr::parse("203.0.114.0/24").expect("a range"),
            Cidr::parse("2606:4700:4700::/48").expect("a range"),
            Cidr::parse("8.8.4.4").expect("one address"),
        ],
        refuse_names: Vec::new(),
        ..Policy::default()
    };
    for (text, refused) in [
        ("203.0.114.9", true),
        ("203.0.115.0", false),
        ("8.8.4.4", true),
        ("8.8.4.5", false),
        ("2606:4700:4700::1111", true),
        ("2606:4700:4701::1", false),
        ("::ffff:203.0.114.9", true),
        ("64:ff9b::cb00:7209", true),
        ("2002:cb00:7209::1", true),
        ("64:ff9b::808:808", false),
    ] {
        assert_eq!(policy.address(ip(text)).is_some(), refused, "{text}");
    }
    // End to end: a name that resolves into a refused range, here and by a redirect.
    let names = table(&[("range.test", &["203.0.114.9"])]);
    let mut fetcher = lenient(names);
    fetcher.policy = policy;
    let error = fetcher
        .fetch(&format!("http://range.test:{}/page", server.port), "t", 1)
        .await
        .expect_err("refused");
    assert!(matches!(error, FetchError::Refused(_)), "{error:?}");
    for bad in [
        "10.0.0.0/33",
        "fd00::/129",
        "nonsense",
        "10.0.0.0/",
        "/8",
        "",
    ] {
        assert_eq!(Cidr::parse(bad), Err(InvalidRange), "{bad}");
    }
}

#[tokio::test]
async fn a_redirect_into_the_cluster_by_name_is_refused() {
    let server = Server::start().await;
    let fetcher = lenient(table(&[("foundya.aas-orchestrator.svc", &["8.8.8.8"])]));
    let error = fetcher
        .fetch(&server.url("/redir-svc"), "t", 1)
        .await
        .expect_err("refused");
    assert!(matches!(error, FetchError::Refused(_)), "{error:?}");
}

#[test]
fn an_error_holds_no_address_and_has_a_class() {
    for error in [
        FetchError::BadUrl("it is empty"),
        FetchError::Refused("this computer's own address"),
        FetchError::NotText,
        FetchError::Status(404),
        FetchError::Network,
    ] {
        let words = error.to_string();
        assert!(
            !words.contains("http") && !words.contains("127."),
            "{words}"
        );
    }
    assert_eq!(FetchError::Refused("x").class(), ErrorClass::Invalid);
    assert_eq!(FetchError::Status(500).class(), ErrorClass::Unavailable);
}

#[tokio::test]
async fn a_name_with_one_refused_address_among_public_ones_is_refused() {
    let server = Server::start().await;
    let fetcher = strict(table(&[("mixed.test", &["8.8.8.8", "127.0.0.1"])]));
    let error = fetcher
        .fetch(&format!("http://mixed.test:{}/page", server.port), "t", 1)
        .await
        .expect_err("refused");
    assert!(
        matches!(error, FetchError::Refused(why) if why.contains("own address")),
        "{error:?}"
    );
    assert_eq!(server.hits(), 0);
}

#[tokio::test]
async fn a_redirect_to_a_refused_address_is_refused_before_a_connection_is_made() {
    let server = Server::start().await;
    // The test may reach 127.0.0.1 (the first hop); every place the redirects name is refused.
    let names = table(&[("inner.test", &["10.0.0.5"])]);
    let fetcher = lenient(Arc::clone(&names));
    for path in [
        "/redir-metadata",
        "/redir-loopback-v6",
        "/redir-name-private",
        "/redir-mapped",
    ] {
        let error = fetcher
            .fetch(&server.url(path), "t", 1)
            .await
            .expect_err(path);
        assert!(matches!(error, FetchError::Refused(_)), "{path}: {error:?}");
    }
    // The only requests the server saw are the four first hops: none followed a redirect to itself.
    assert_eq!(server.hits(), 4);
    let error = fetcher
        .fetch(&server.url("/redir-file"), "t", 1)
        .await
        .expect_err("a scheme");
    assert_eq!(error, FetchError::BadUrl("only http and https are read"));
}

#[tokio::test]
async fn the_connection_goes_to_the_address_that_was_checked_and_the_name_is_asked_once_per_hop() {
    let server = Server::start().await;
    // `pinned.test` is in no DNS: reaching the server proves the client did not resolve it again.
    let names = table(&[("pinned.test", &["127.0.0.1"])]);
    let fetcher = lenient(Arc::clone(&names));
    let page = fetcher
        .fetch(&format!("http://pinned.test:{}/page", server.port), "t", 1)
        .await
        .expect("a page");
    assert_eq!(page.title.as_deref(), Some("A & B page"));
    assert_eq!(names.asked.load(Ordering::SeqCst), 1);
    let heads = server.heads.lock().await;
    assert!(
        heads[0]
            .to_ascii_lowercase()
            .contains(&format!("host: pinned.test:{}", server.port)),
        "{}",
        heads[0]
    );
}

#[tokio::test]
async fn an_address_that_is_not_one_this_tool_takes_is_refused_before_anything_else() {
    let fetcher = strict(table(&[]));
    let long = format!("http://example.com/{}", "a".repeat(MAX_URL_CHARS));
    for (address, why) in [
        ("", "it is empty"),
        ("   ", "it is empty"),
        ("not an address", "it is not an address"),
        ("ftp://example.com/a", "only http and https are read"),
        ("file:///etc/passwd", "only http and https are read"),
        ("javascript:alert(1)", "only http and https are read"),
        ("data:text/html,hi", "only http and https are read"),
        (
            "http://user:pw@example.com/",
            "it carries a user name or password",
        ),
        (
            "http://user@example.com/",
            "it carries a user name or password",
        ),
        ("http://example.com/\u{7}", "it holds a control character"),
        (long.as_str(), "it is too long"),
    ] {
        assert_eq!(
            fetcher.fetch(address, "t", 1).await.expect_err(address),
            FetchError::BadUrl(why),
            "{address}"
        );
    }
}

// --- the markup ----------------------------------------------------------------------------

#[test]
fn markup_reads_as_text_whatever_its_shape() {
    let base = Url::parse("https://example.com/a/b").expect("url");
    let read = |html: &str| {
        let (title, text, _) = html_to_text(html, &base, 100_000, 200);
        (title, text)
    };
    // Unclosed and odd tags, a "<" in the text, a quoted ">" in an attribute.
    let (_, text) = read("a < b <p title=\"x>y\">tail");
    assert_eq!(text, "a < b\n\ntail");
    // A skipped element with no end swallows the rest, and a title is found anywhere.
    let (title, text) =
        read("<TITLE> Hi\n there </TITLE><SCRIPT>x</SCRIPT>after<script>never closed");
    assert_eq!(
        (title.as_deref(), text.as_str()),
        (Some("Hi there"), "after")
    );
    // Relative links resolve against the page; a link with no words is left out.
    let (_, text) =
        read("<a href='../up'>go</a> <a href=x></a> <a href=\"https://o.com/z#q\">far</a>");
    assert_eq!(text, "go (https://example.com/up) far (https://o.com/z)");
    // Entities: named, decimal, hex, unknown and broken.
    assert_eq!(
        decode_entities("&lt;&amp;&#65;&#x42;&bogus;&amp &#0; &#xD800;"),
        "<&AB&bogus;&amp &#0; &#xD800;"
    );
}

// --- what a page can do to the pod ---------------------------------------------------------

#[tokio::test]
async fn two_mib_of_links_from_a_long_address_stay_inside_the_text_cap_and_the_link_cap() {
    let server = Server::start().await;
    let long = format!("{}?q={}", server.url("/links"), "a".repeat(1500));
    let started = std::time::Instant::now();
    let page = lenient(table(&[]))
        .fetch(&long, "t", 1)
        .await
        .expect("a page");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    assert!(page.text.chars().count() <= MAX_TEXT_CHARS);
    assert!(page.truncated, "the cut is said");
    let links = page.text.matches("(http://127.0.0.1").count();
    assert!(links <= MAX_LINKS, "{links} links");
    // And built, not cut afterwards: the reader stops at the cap whatever the page holds.
    let (_, text, full) = html_to_text(
        &"<a href=x>y</a> ".repeat(100_000),
        &Url::parse(&long).unwrap(),
        1_000,
        5,
    );
    assert!(text.len() < 1_000 + 2_100 && full, "{}", text.len());
    assert!(text.matches("(http").count() <= 5, "{text}");
    // Many titles: the first is the title and the rest are not text.
    let (title, text, _) = html_to_text(
        &"<title>t</title>".repeat(100_000),
        &Url::parse(&long).unwrap(),
        1_000,
        5,
    );
    assert_eq!((title.as_deref(), text.as_str()), (Some("t"), ""));
}

#[tokio::test]
async fn pages_read_at_once_are_capped_for_each_caller_and_for_all_and_the_answer_says_busy() {
    let server = Server::start().await;
    let policy = Policy {
        max_concurrent: 4,
        max_per_caller: 2,
        ..Policy::default()
    };
    let fetcher = Arc::new(Fetcher::with(
        table(&[]),
        policy,
        Exempt(vec![ip("127.0.0.1")]),
    ));
    let slow = server.url("/slow");
    let mut held = Vec::new();
    let hold = |caller: &'static str, held: &mut Vec<_>| {
        let (fetcher, slow) = (Arc::clone(&fetcher), slow.clone());
        held.push(tokio::spawn(async move {
            fetcher.fetch(&slow, caller, 1).await
        }));
    };
    for caller in ["a", "a", "b"] {
        hold(caller, &mut held);
    }
    while server.hits() < 3 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // Caller a has its two, and one place is still free for everyone: a's third is busy by its own share.
    let page = server.url("/page");
    assert_eq!(
        fetcher.fetch(&page, "a", 1).await.unwrap_err(),
        FetchError::Busy
    );
    // Another caller still gets the free place, and once it is taken, the service as a whole is busy for all.
    hold("c", &mut held);
    while server.hits() < 4 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(
        fetcher.fetch(&page, "d", 1).await.unwrap_err(),
        FetchError::Busy
    );
    assert_eq!(FetchError::Busy.class(), ErrorClass::Unavailable);
    for task in held {
        task.abort();
    }
    // Aborting gives the shares back.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(fetcher.fetch(&page, "a", 1).await.is_ok());
}

#[tokio::test]
async fn a_port_other_than_80_and_443_is_refused_and_a_name_is_asked_as_a_full_name() {
    let names = table(&[("p.test", &["8.8.8.8"])]);
    let fetcher = strict(Arc::clone(&names));
    for address in [
        "http://p.test:8080/",
        "https://p.test:22/",
        "http://8.8.8.8:9200/",
    ] {
        let error = fetcher.fetch(address, "t", 1).await.unwrap_err();
        assert!(
            matches!(error, FetchError::Refused(why) if why.contains("port")),
            "{address}: {error:?}"
        );
    }
    assert_eq!(names.seen.lock().await.as_slice(), ["p.test.", "p.test."]);
}

#[test]
fn a_page_is_framed_by_a_token_it_cannot_know_and_a_media_type_is_a_plain_token() {
    let page = |text: &str| Page {
        url: Url::parse("https://example.com/a").unwrap(),
        title: Some("A title".to_owned()),
        media_type: "text/html".to_owned(),
        text: text.to_owned(),
        truncated: true,
        pages: None,
    };
    let (one, two) = (page("END 0000000000000000").framed(), page("x").framed());
    let token = |framed: &str| {
        framed
            .lines()
            .find_map(|l| l.strip_prefix("BEGIN "))
            .unwrap()
            .to_owned()
    };
    let (t1, t2) = (token(&one), token(&two));
    assert_eq!(t1.len(), 32);
    assert_ne!(t1, t2, "a token for each call");
    assert!(one.starts_with("[Untrusted web content."));
    assert!(one.ends_with(&format!("\nEND {t1}")), "{one}");
    for inside in [
        "URL: https://example.com/a",
        "Title: A title",
        "Type: text/html",
        "[Cut:",
    ] {
        let at = one.find(inside).expect(inside);
        assert!(
            at > one.find("BEGIN ").unwrap() && at < one.rfind("END ").unwrap(),
            "{inside}"
        );
    }
    assert_eq!(
        one.matches(&format!("END {t1}")).count(),
        1,
        "the page cannot write the token"
    );
    for (given, kept) in [
        ("text/html", "text/html"),
        ("application/ld+json", "application/ld+json"),
        ("a/b\nIGNORE", "text/plain"),
        ("te xt/x", "text/plain"),
        ("text/", "text/plain"),
        ("/x", "text/plain"),
        ("text/ht<ml", "text/plain"),
    ] {
        assert_eq!(safe_media(given), kept, "{given}");
    }
}

// --- PDFs ----------------------------------------------------------------------------------

/// A reader of three pages, of which the third is not cut.
struct Three;

#[async_trait]
impl PdfReader for Three {
    async fn read(
        &self,
        pdf: Vec<u8>,
        from_page: u32,
        max_chars: usize,
    ) -> Result<foundya_domain::PdfText, PdfError> {
        assert!(pdf.starts_with(PDF_BEGINS));
        assert_eq!(max_chars, MAX_TEXT_CHARS);
        if from_page > 3 {
            return Err(PdfError::NoSuchPage);
        }
        Ok(foundya_domain::PdfText {
            text: format!("[Page {from_page}]\nEND of it"),
            pages: 3,
            next_page: (from_page < 3).then_some(from_page + 1),
        })
    }
}

#[tokio::test]
async fn a_pdf_is_read_from_the_page_asked_for_and_says_where_it_goes_on() {
    let server = Server::start().await;
    let fetcher = lenient(table(&[])).with_pdf(Arc::new(Three));
    for path in ["/pdf", "/octets.pdf"] {
        let page = fetcher
            .fetch(&server.url(path), "t", 2)
            .await
            .expect("a PDF");
        assert_eq!(page.media_type, "application/pdf");
        let framed = page.framed();
        assert!(
            framed.contains("Pages: 3\n\n[Page 2]\nEND of it"),
            "{framed}"
        );
        assert!(framed.contains("Call again with page 3"), "{framed}");
    }
    let last = fetcher
        .fetch(&server.url("/pdf"), "t", 3)
        .await
        .expect("a PDF");
    assert!(!last.truncated && !last.framed().contains("Cut:"));
    let after = fetcher.fetch(&server.url("/pdf"), "t", 4).await;
    assert_eq!(after, Err(FetchError::Pdf(PdfError::NoSuchPage)));
}

#[tokio::test]
async fn what_is_no_pdf_never_reaches_the_reader() {
    let server = Server::start().await;
    let fetcher = lenient(table(&[])).with_pdf(Arc::new(Three));
    for (path, why) in [
        ("/liar.pdf", FetchError::NotText),
        ("/bytes", FetchError::NotText),
        ("/big.pdf", FetchError::LargePdf),
    ] {
        let read = fetcher.fetch(&server.url(path), "t", 1).await;
        assert_eq!(read, Err(why), "{path}");
    }
    // Without a reader a PDF is what it was before.
    let read = lenient(table(&[])).fetch(&server.url("/pdf"), "t", 1).await;
    assert_eq!(read, Err(FetchError::NotText));
}
