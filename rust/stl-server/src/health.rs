//! `stl-server health`: asks a running server whether it answers, for Docker's `HEALTHCHECK`
//! (the image has no curl). Exit code 0 when `/api/auth/status` answers 200, 1 otherwise.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use crate::config::DEFAULT_BIND;

const USAGE: &str = "usage: stl-server health [--url URL | --bind ADDRESS]";

/// How long the whole request may take: Docker's own timeout is longer.
const TIMEOUT: Duration = Duration::from_secs(10);

/// The address of the server's status page: `url` as given, else built from the address the
/// server binds (`--bind`, `STL_BIND`, the default), a wildcard address asked on loopback.
pub fn status_url(url: Option<&str>, bind: Option<&str>) -> Result<String, String> {
    if let Some(u) = url {
        return Ok(format!("{}/api/auth/status", u.trim_end_matches('/')));
    }
    let bind = bind.unwrap_or(DEFAULT_BIND);
    let mut addr: SocketAddr = bind.parse().map_err(|_| format!("not an address: {bind}"))?;
    match addr.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => addr.set_ip(Ipv4Addr::LOCALHOST.into()),
        IpAddr::V6(ip) if ip.is_unspecified() => addr.set_ip(Ipv6Addr::LOCALHOST.into()),
        _ => {}
    }
    Ok(format!("http://{addr}/api/auth/status"))
}

/// Ask `url`; an error says why it is not healthy.
pub fn check(url: &str) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(TIMEOUT)).http_status_as_error(false).build().into();
    let resp = agent.get(url).call().map_err(|e| format!("{url}: {e}"))?;
    match resp.status().as_u16() {
        200 => Ok(()),
        s => Err(format!("{url}: status {s}")),
    }
}

/// The command line: `health [--url URL] [--bind ADDRESS]`.
pub fn cli(args: &[String]) -> Result<(), String> {
    let (mut url, mut bind) = (None, std::env::var("STL_BIND").ok());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--url" => url = Some(it.next().ok_or(USAGE)?.clone()),
            "--bind" => bind = Some(it.next().ok_or(USAGE)?.clone()),
            _ => return Err(USAGE.into()),
        }
    }
    check(&status_url(url.as_deref(), bind.as_deref())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_url_comes_from_the_bind_address() {
        assert_eq!(status_url(None, None).unwrap(), "http://127.0.0.1:8770/api/auth/status");
        assert_eq!(status_url(None, Some("0.0.0.0:9000")).unwrap(), "http://127.0.0.1:9000/api/auth/status");
        assert_eq!(status_url(None, Some("[::]:9000")).unwrap(), "http://[::1]:9000/api/auth/status");
        assert_eq!(status_url(None, Some("192.168.1.5:8770")).unwrap(), "http://192.168.1.5:8770/api/auth/status");
        assert_eq!(status_url(Some("https://stl.example/"), Some("0.0.0.0:1")).unwrap(), "https://stl.example/api/auth/status");
        assert!(status_url(None, Some("nonsense")).is_err());
    }
}
