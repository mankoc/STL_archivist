//! Guarded fetches of web pages and pictures for "Import from a web page" (an editor
//! pastes a model page's address). The server must not become a way into its own network:
//! only http(s), only public addresses (checked on every connection the request makes, so
//! redirects and DNS answers that change between lookups are covered), bounded in size
//! and time.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use ureq::ResponseExt;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

/// The largest page read.
pub const MAX_PAGE_BYTES: u64 = 8 * 1024 * 1024;
/// The largest picture read.
pub const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
/// The most pictures fetched in one request.
pub const MAX_IMAGES: usize = 30;
const TIMEOUT: Duration = Duration::from_secs(30);
const REDIRECTS: u32 = 5;
/// A browser's: several model sites answer scripts with an error page.
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

/// Why a fetch failed, in words for the user.
#[derive(Debug)]
pub struct FetchError(pub String);

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// An address on the public internet: not this machine, a private or local network,
/// or a reserved range.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => public_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return public_v4(v4);
            }
            let s = v6.segments();
            !(v6.is_unspecified()
                || v6.is_loopback()
                || v6.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00 // unique local
                || (s[0] & 0xffc0) == 0xfe80 // link-local
                || (s[0] & 0xffc0) == 0xfec0 // site-local (deprecated)
                || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
                || (s[0] == 0x0064 && s[1] == 0xff9b) // NAT64: an IPv4 address inside
                || (s[0] == 0x2002) // 6to4: likewise
                || v6 == Ipv6Addr::from([0, 0, 0, 0, 0, 0, 0, 1])
                || s[..6] == [0, 0, 0, 0, 0, 0]) // IPv4-compatible (deprecated)
        }
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || o[0] == 0
        || (o[0] == 100 && (o[1] & 0xc0) == 64) // carrier-grade NAT
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // IETF protocol assignments
        || (o[0] == 198 && (o[1] & 0xfe) == 18) // benchmarking
        || o[0] >= 240) // reserved
}

/// The system resolver, keeping only public addresses.
#[derive(Debug, Default)]
struct PublicOnly(DefaultResolver);

impl Resolver for PublicOnly {
    fn resolve(&self, uri: &ureq::http::Uri, config: &ureq::config::Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        if !matches!(uri.scheme_str(), Some("http" | "https")) {
            return Err(ureq::Error::Other("only http and https addresses can be read".into()));
        }
        let found = self.0.resolve(uri, config, timeout)?;
        let mut out = self.empty();
        for a in found.iter().filter(|a: &&SocketAddr| is_public(a.ip())) {
            out.push(*a);
        }
        if out.is_empty() {
            return Err(ureq::Error::Other(format!("{} is not a public address", uri.host().unwrap_or_default()).into()));
        }
        Ok(out)
    }
}

fn agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .max_redirects(REDIRECTS)
        .user_agent(USER_AGENT)
        // A proxy would be the one connection the resolver sees.
        .proxy(None)
        .https_only(false)
        .build();
    ureq::Agent::with_parts(config, DefaultConnector::default(), PublicOnly::default())
}

/// `url` checked before anything is sent: http(s), a host, no user name.
pub fn check_url(url: &str) -> Result<url::Url, FetchError> {
    let u = url::Url::parse(url.trim()).map_err(|_| FetchError(format!("{url} is not a web address")))?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err(FetchError("only http and https addresses can be read".into()));
    }
    if u.host_str().is_none_or(str::is_empty) {
        return Err(FetchError(format!("{url} names no host")));
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err(FetchError("addresses with a user name are not read".into()));
    }
    Ok(u)
}

fn reason(e: ureq::Error) -> FetchError {
    FetchError(match e {
        ureq::Error::StatusCode(c) => format!("the site answered {c}"),
        ureq::Error::Timeout(_) => "the site did not answer in time".into(),
        ureq::Error::BodyExceedsLimit(_) => "the answer is too large".into(),
        ureq::Error::TooManyRedirects => "too many redirects".into(),
        other => other.to_string(),
    })
}

/// GET `url`: its final address (after redirects), content type and at most `limit` bytes.
pub fn get(url: &str, limit: u64) -> Result<(String, Option<String>, Vec<u8>), FetchError> {
    let u = check_url(url)?;
    let mut resp = agent().get(u.as_str()).header("Accept-Language", "en").call().map_err(reason)?;
    let final_url = resp.get_uri().to_string();
    let kind = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).map(str::to_string);
    let body = resp.body_mut().with_config().limit(limit).read_to_vec().map_err(reason)?;
    Ok((final_url, kind, body))
}

/// The page at `url` as text, and its final address.
pub fn page(url: &str) -> Result<(String, String), FetchError> {
    let (final_url, kind, body) = get(url, MAX_PAGE_BYTES)?;
    if let Some(k) = kind.as_deref()
        && !(k.contains("html") || k.contains("xml") || k.starts_with("text/"))
    {
        return Err(FetchError(format!("{url} is not a web page ({k})")));
    }
    Ok((String::from_utf8_lossy(&body).into_owned(), final_url))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_addresses_pass() {
        for ip in ["127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.1", "169.254.169.254", "100.64.0.1", "0.0.0.0", "255.255.255.255", "224.0.0.1", "192.0.2.1", "198.18.0.1", "240.0.0.1", "::1", "::", "fe80::1", "fd00::1", "::ffff:127.0.0.1", "::ffff:10.0.0.1", "64:ff9b::a00:1", "2002:a00:1::", "2001:db8::1"] {
            assert!(!is_public(ip.parse().unwrap()), "{ip} must be refused");
        }
        for ip in ["93.184.216.34", "1.1.1.1", "8.8.8.8", "2606:4700::1111", "::ffff:8.8.8.8"] {
            assert!(is_public(ip.parse().unwrap()), "{ip} is public");
        }
    }

    #[test]
    fn addresses_are_checked_before_anything_is_sent() {
        for bad in ["file:///etc/passwd", "ftp://example.com/", "javascript:alert(1)", "http://user:pw@example.com/", "not a url", "http://"] {
            assert!(check_url(bad).is_err(), "{bad} must be refused");
        }
        assert!(check_url("https://cults3d.com/en/3d-model/x").is_ok());
    }

    #[test]
    fn local_hosts_are_refused_when_connecting() {
        // A server listening here would answer: the guard must stop the request first.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        for url in [format!("http://127.0.0.1:{port}/"), format!("http://localhost:{port}/"), format!("http://[::1]:{port}/")] {
            let e = get(&url, 1024).unwrap_err();
            assert!(e.0.contains("not a public address"), "{url}: {e}");
        }
    }
}
