//! Reads one web page as text, for the `web_fetch` tool. The pod that runs this sits inside a cluster, so the rules about
//! where it may connect are the whole of its safety, and each has a test against a local server:
//!
//! * Only `http` and `https`, with no user name or password in the address, at most [`MAX_URL_CHARS`] characters.
//! * A host name is refused by its shape when it names the cluster or a private network ([`Policy::name`]), then resolved
//!   here, and **every** address it gives is checked ([`Policy::address`]): one refused address refuses the name.
//! * The connection goes to the address that was checked, never to the name again (`resolve_to_addrs`), so a name cannot
//!   change between the check and the use.
//! * The HTTP client follows no redirect. Each hop is read here, checked, and fetched on a connection of its own.
//! * No cookie, no credential, no proxy, no header of the caller's. A client of its own per hop.
//! * Limits: 10 s to connect, 20 s a request, 30 s in all, 2 MiB read, [`MAX_TEXT_CHARS`] of text, text types only. No
//!   script runs: HTML is read as markup.
//!
//! An error never holds the address it refused: its words are fixed ([`FetchError`] is [`Classify`]).

mod addr;
mod html;
#[cfg(test)]
mod tests;

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use foundya_domain::{Classify, ErrorClass};
use url::{Host, Url};

pub use addr::{Cidr, InvalidRange, Policy, refusal};

/// The longest address the tool takes, in characters.
pub const MAX_URL_CHARS: usize = 2048;

/// The most characters of a page's text returned.
pub const MAX_TEXT_CHARS: usize = 50_000;

const MAX_REDIRECTS: usize = 5;
const MAX_BODY_BYTES: usize = 2 << 20;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(30);

/// What the page's server is told we are.
pub const USER_AGENT: &str = concat!(
    "foundya/",
    env!("CARGO_PKG_VERSION"),
    " web_fetch (+https://github.com/vaam-apps/foundya-rs)"
);

/// What turns a name into addresses. The system's resolver in the app; a table in a test.
#[async_trait]
pub trait Resolve: Send + Sync + 'static {
    /// The addresses of `host`, with `port` on each.
    async fn resolve(&self, host: &str, port: u16) -> std::io::Result<Vec<SocketAddr>>;
}

/// The system's resolver, off the async threads.
struct System;

#[async_trait]
impl Resolve for System {
    async fn resolve(&self, host: &str, port: u16) -> std::io::Result<Vec<SocketAddr>> {
        use std::net::ToSocketAddrs as _;
        let host = host.to_owned();
        tokio::task::spawn_blocking(move || {
            (host.as_str(), port)
                .to_socket_addrs()
                .map(Iterator::collect)
        })
        .await
        .map_err(std::io::Error::other)?
    }
}

/// Why a page was not read. Each is said to the model in a sentence it can act on, and holds no address.
#[derive(Debug, PartialEq, Eq)]
pub enum FetchError {
    /// The address is not one this tool takes.
    BadUrl(&'static str),
    /// The name did not resolve.
    NoAddress,
    /// The host's name, or an address it resolved to (the first address or a redirect's), is one the rule refuses. The
    /// words say why; the host is not repeated.
    Refused(&'static str),
    /// More redirects than [`MAX_REDIRECTS`], or one with no usable place.
    Redirects,
    /// The server answered something other than a page.
    Status(u16),
    /// The page is not a text type.
    NotText,
    /// The server used a content encoding this tool does not read.
    Encoded,
    /// It took too long.
    Timeout,
    /// It could not connect or the connection broke.
    Network,
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadUrl(why) => write!(f, "The address is not usable: {why}."),
            Self::NoAddress => f.write_str(
                "The address's host did not resolve to any address. Check the spelling.",
            ),
            Self::Refused(why) => write!(
                f,
                "Refused: the host is {why}. This tool reads pages on the public internet only."
            ),
            Self::Redirects => f.write_str(
                "The page redirected too many times, or to a place that could not be followed.",
            ),
            Self::Status(code) => write!(f, "The server answered with status {code}, not a page."),
            Self::NotText => f.write_str(
                "The address is not a text page. This tool reads HTML, plain text, Markdown, JSON and XML only.",
            ),
            Self::Encoded => f.write_str(
                "The server sent the page in an encoding this tool does not read.",
            ),
            Self::Timeout => f.write_str("The server took too long to answer."),
            Self::Network => f.write_str(
                "The page could not be reached: the server is down.",
            ),
        }
    }
}

impl Classify for FetchError {
    /// The request is wrong ([`ErrorClass::Invalid`]) or the page could not be had ([`ErrorClass::Unavailable`]).
    fn class(&self) -> ErrorClass {
        match self {
            Self::BadUrl(_)
            | Self::Refused(_)
            | Self::NotText
            | Self::Encoded
            | Self::NoAddress => ErrorClass::Invalid,
            Self::Redirects | Self::Status(_) | Self::Timeout | Self::Network => {
                ErrorClass::Unavailable
            }
        }
    }
}

/// A page, read.
#[derive(Debug, PartialEq, Eq)]
pub struct Page {
    /// Where it ended, after the redirects.
    pub url: Url,
    /// The page's title, when it has one.
    pub title: Option<String>,
    /// Its media type, without parameters.
    pub media_type: String,
    /// Its text, at most [`MAX_TEXT_CHARS`] characters.
    pub text: String,
    /// How many characters of text were cut off the end.
    pub cut: usize,
}

/// What a test may change; empty everywhere else. An address listed here passes the rule, so a test can reach its own
/// server on loopback. Nothing outside tests builds one with an entry.
#[derive(Clone, Default)]
struct Exempt(Vec<IpAddr>);

/// Reads pages under the rules of this crate.
pub struct Fetcher {
    resolver: Arc<dyn Resolve>,
    policy: Policy,
    exempt: Exempt,
}

impl Fetcher {
    /// A fetcher over the system's resolver, under the built-in rule and `policy`.
    #[must_use]
    pub fn new(policy: Policy) -> Self {
        Self {
            resolver: Arc::new(System),
            policy,
            exempt: Exempt::default(),
        }
    }

    /// Reads `address`.
    ///
    /// # Errors
    /// [`FetchError`], with the reason.
    pub async fn fetch(&self, address: &str) -> Result<Page, FetchError> {
        match tokio::time::timeout(TOTAL_TIMEOUT, self.run(address)).await {
            Ok(done) => done,
            Err(_) => Err(FetchError::Timeout),
        }
    }

    async fn run(&self, address: &str) -> Result<Page, FetchError> {
        let mut url = parse(address)?;
        for hop in 0..=MAX_REDIRECTS {
            let addrs = self.checked(&url).await?;
            let response = send(&url, &addrs).await?;
            let status = response.status();
            if status.is_redirection() {
                let place = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .and_then(|place| url.join(place.trim()).ok());
                // A 304 or a 300 with no place is not a redirect we can follow.
                let (true, Some(place)) = (hop < MAX_REDIRECTS, place) else {
                    return Err(FetchError::Redirects);
                };
                url = parse(place.as_str())?;
                continue;
            }
            if !status.is_success() {
                return Err(FetchError::Status(status.as_u16()));
            }
            return read(url, response).await;
        }
        Err(FetchError::Redirects)
    }

    /// The addresses of `url`'s host, every one of them checked: one refused refuses the host.
    async fn checked(&self, url: &Url) -> Result<Vec<SocketAddr>, FetchError> {
        let port = url
            .port_or_known_default()
            .ok_or(FetchError::BadUrl("it has no port"))?;
        let addrs = match url.host().ok_or(FetchError::BadUrl("it has no host"))? {
            Host::Ipv4(ip) => vec![SocketAddr::new(IpAddr::V4(ip), port)],
            Host::Ipv6(ip) => vec![SocketAddr::new(IpAddr::V6(ip), port)],
            Host::Domain(name) => {
                if let Some(why) = self.policy.name(name) {
                    return Err(FetchError::Refused(why));
                }
                self.resolver
                    .resolve(name, port)
                    .await
                    .map_err(|_| FetchError::NoAddress)?
            }
        };
        if addrs.is_empty() {
            return Err(FetchError::NoAddress);
        }
        for addr in &addrs {
            if self.exempt.0.contains(&addr.ip()) {
                continue;
            }
            if let Some(why) = self.policy.address(addr.ip()) {
                return Err(FetchError::Refused(why));
            }
        }
        Ok(addrs)
    }
}

/// `address` as a URL this tool may fetch.
fn parse(address: &str) -> Result<Url, FetchError> {
    let address = address.trim();
    if address.is_empty() {
        return Err(FetchError::BadUrl("it is empty"));
    }
    if address.chars().count() > MAX_URL_CHARS {
        return Err(FetchError::BadUrl("it is too long"));
    }
    if address.chars().any(char::is_control) {
        return Err(FetchError::BadUrl("it holds a control character"));
    }
    let mut url = Url::parse(address).map_err(|_| FetchError::BadUrl("it is not an address"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(FetchError::BadUrl("only http and https are read"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(FetchError::BadUrl("it carries a user name or password"));
    }
    if url.host().is_none() {
        return Err(FetchError::BadUrl("it has no host"));
    }
    url.set_fragment(None);
    Ok(url)
}

/// One GET of `url`, on a connection to the checked `addrs`. The client is this call's own: no
/// cookie, no credential, no proxy, no redirect, and the name is pinned to what was checked.
async fn send(url: &Url, addrs: &[SocketAddr]) -> Result<reqwest::Response, FetchError> {
    let mut client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .user_agent(USER_AGENT)
        .pool_max_idle_per_host(0);
    if let Some(Host::Domain(name)) = url.host() {
        client = client.resolve_to_addrs(name, addrs);
    }
    let client = client.build().map_err(|_| FetchError::Network)?;
    client
        .get(url.as_str())
        .header(
            reqwest::header::ACCEPT,
            "text/html,application/xhtml+xml,text/plain,text/markdown,application/json,application/xml;q=0.9,*/*;q=0.1",
        )
        .header(reqwest::header::ACCEPT_ENCODING, "identity")
        .send()
        .await
        .map_err(|error| {
            if error.is_timeout() {
                FetchError::Timeout
            } else {
                FetchError::Network
            }
        })
}

/// The page `response` is, read up to the limits.
async fn read(url: Url, mut response: reqwest::Response) -> Result<Page, FetchError> {
    let headers = response.headers();
    if headers
        .get(reqwest::header::CONTENT_ENCODING)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|encoding| {
            !encoding.trim().is_empty() && !encoding.trim().eq_ignore_ascii_case("identity")
        })
    {
        return Err(FetchError::Encoded);
    }
    let content_type = headers
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let media_type = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    // A server that names no type is read as HTML when it looks like it, below.
    if !media_type.is_empty() && !is_text(&media_type) {
        return Err(FetchError::NotText);
    }
    let charset = content_type
        .split(';')
        .skip(1)
        .find_map(|param| {
            let (key, value) = param.split_once('=')?;
            key.trim()
                .eq_ignore_ascii_case("charset")
                .then(|| value.trim().trim_matches('"').to_ascii_lowercase())
        })
        .unwrap_or_default();
    let mut body: Vec<u8> = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| {
        if error.is_timeout() {
            FetchError::Timeout
        } else {
            FetchError::Network
        }
    })? {
        let room = MAX_BODY_BYTES - body.len();
        body.extend_from_slice(&chunk[..chunk.len().min(room)]);
        if body.len() >= MAX_BODY_BYTES {
            break;
        }
    }
    let text = decode(&body, &charset);
    let looks_html = text.trim_start().get(..15).is_some_and(|head| {
        head.to_ascii_lowercase().starts_with("<!doctype html")
            || head.to_ascii_lowercase().starts_with("<html")
    });
    let as_html = matches!(media_type.as_str(), "text/html" | "application/xhtml+xml")
        || (media_type.is_empty() && looks_html);
    let (title, text, media_type) = if as_html {
        let (title, text) = html::html_to_text(&text, &url);
        (
            title,
            text,
            if media_type.is_empty() {
                "text/html".to_owned()
            } else {
                media_type
            },
        )
    } else {
        (
            None,
            text.trim().to_owned(),
            if media_type.is_empty() {
                "text/plain".to_owned()
            } else {
                media_type
            },
        )
    };
    let total = text.chars().count();
    let (text, cut) = match text.char_indices().nth(MAX_TEXT_CHARS) {
        Some((at, _)) => (text[..at].to_owned(), total - MAX_TEXT_CHARS),
        None => (text, 0),
    };
    Ok(Page {
        url,
        title,
        media_type,
        text,
        cut,
    })
}

/// Whether a media type is one of text.
fn is_text(media_type: &str) -> bool {
    media_type.starts_with("text/")
        || matches!(
            media_type,
            "application/json"
                | "application/xml"
                | "application/xhtml+xml"
                | "application/ld+json"
                | "application/rss+xml"
                | "application/atom+xml"
                | "application/x-ndjson"
        )
        || media_type.ends_with("+json")
        || media_type.ends_with("+xml")
}

/// `bytes` as text: UTF-8 unless the server said Latin-1, and never a failure.
fn decode(bytes: &[u8], charset: &str) -> String {
    match charset {
        "iso-8859-1" | "latin1" | "latin-1" | "windows-1252" | "us-ascii" | "ascii" => {
            bytes.iter().map(|b| char::from(*b)).collect()
        }
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}
