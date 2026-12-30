//! The address a request comes from: its peer, or behind a reverse proxy the
//! server trusts (`trusted_proxies`), the address that proxy forwarded. Sign-in
//! limits count failures per name and address ([`crate::auth::LoginThrottle`]).

use std::net::IpAddr;
use std::str::FromStr;

use axum::http::HeaderMap;
use serde::Deserialize;

/// An address, or a range of them (`192.0.2.7`, `10.0.0.0/8`, `fd00::/8`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct IpRange {
    net: IpAddr,
    bits: u8,
}

impl FromStr for IpRange {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let s = s.trim();
        let bad = || format!("{s:?} is not an address or a range of them (such as 10.0.0.0/8)");
        let (addr, bits) = match s.split_once('/') {
            Some((a, b)) => (a, Some(b.parse::<u8>().map_err(|_| bad())?)),
            None => (s, None),
        };
        let net = canonical(addr.parse().map_err(|_| bad())?);
        let max = if net.is_ipv4() { 32 } else { 128 };
        let bits = bits.unwrap_or(max);
        if bits > max {
            return Err(bad());
        }
        Ok(IpRange { net: mask(net, bits), bits })
    }
}

impl TryFrom<String> for IpRange {
    type Error = String;

    fn try_from(s: String) -> Result<Self, String> {
        s.parse()
    }
}

impl IpRange {
    /// `ip` is in this network (an IPv4 address in IPv6 form counts as IPv4).
    pub fn contains(&self, ip: IpAddr) -> bool {
        let ip = canonical(ip);
        ip.is_ipv4() == self.net.is_ipv4() && mask(ip, self.bits) == self.net
    }
}

/// `ip` with only its first `bits` bits.
fn mask(ip: IpAddr, bits: u8) -> IpAddr {
    match ip {
        IpAddr::V4(a) => IpAddr::V4((u32::from(a) & u32::MAX.checked_shl(32 - u32::from(bits)).unwrap_or(0)).into()),
        IpAddr::V6(a) => IpAddr::V6((u128::from(a) & u128::MAX.checked_shl(128 - u32::from(bits)).unwrap_or(0)).into()),
    }
}

/// An IPv4 address that a dual-stack socket gives as IPv6 (`::ffff:192.0.2.7`) as
/// IPv4.
fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(a) => a.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    }
}

/// The address a request comes from: its `peer`, or when that is one of the
/// `trusted` proxies, the nearest address they forwarded that is not one of them
/// (`X-Forwarded-For`, else `Forwarded: for=`, else `X-Real-IP`). Addresses
/// further back were sent by the client, which can write anything there.
pub fn client_ip(peer: IpAddr, headers: &HeaderMap, trusted: &[IpRange]) -> IpAddr {
    let is_trusted = |ip: IpAddr| trusted.iter().any(|r| r.contains(ip));
    let mut client = canonical(peer);
    if !is_trusted(client) {
        return client;
    }
    for hop in forwarded_chain(headers).into_iter().rev() {
        // An address it could not read ("unknown", a hidden name): the client stays
        // the last one known.
        let Some(ip) = hop else { break };
        client = canonical(ip);
        if !is_trusted(client) {
            break;
        }
    }
    client
}

/// The forwarded addresses, the client's first: each hop's, `None` where it gave
/// none that reads as an address.
fn forwarded_chain(headers: &HeaderMap) -> Vec<Option<IpAddr>> {
    let values = |name: &str| -> Vec<String> {
        headers.get_all(name).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(',')).map(|v| v.trim().to_string()).collect()
    };
    let xff = values("x-forwarded-for");
    if !xff.is_empty() {
        return xff.iter().map(|v| node_ip(v)).collect();
    }
    let forwarded = values("forwarded");
    if !forwarded.is_empty() {
        return forwarded
            .iter()
            .map(|hop| {
                hop.split(';')
                    .filter_map(|kv| kv.trim().split_once('='))
                    .find(|(k, _)| k.trim().eq_ignore_ascii_case("for"))
                    .and_then(|(_, v)| node_ip(v))
            })
            .collect();
    }
    values("x-real-ip").iter().map(|v| node_ip(v)).collect()
}

/// A forwarded node's address: `192.0.2.7`, `192.0.2.7:4711`, `2001:db8::1`,
/// `"[2001:db8::1]:4711"`.
fn node_ip(v: &str) -> Option<IpAddr> {
    let v = v.trim().trim_matches('"');
    if let Some(rest) = v.strip_prefix('[') {
        return rest.split_once(']')?.0.parse().ok();
    }
    v.parse().ok().or_else(|| v.rsplit_once(':').and_then(|(ip, _)| ip.parse::<std::net::Ipv4Addr>().ok()).map(IpAddr::V4))
}

/// What sign-in failures are counted against: an IPv4 address, or the /64 network
/// of an IPv6 one (a computer usually has a whole /64 to itself).
pub fn throttle_key(ip: IpAddr) -> IpAddr {
    match canonical(ip) {
        v6 @ IpAddr::V6(_) => mask(v6, 64),
        v4 => v4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn ranges() {
        let r: IpRange = "10.0.0.0/8".parse().unwrap();
        assert!(r.contains(ip("10.1.2.3")));
        assert!(r.contains(ip("::ffff:10.1.2.3")), "as a dual-stack socket gives it");
        assert!(!r.contains(ip("11.0.0.1")));
        assert!(!r.contains(ip("::a01:203")), "IPv6 is another address");
        let one: IpRange = " 192.0.2.7 ".parse().unwrap();
        assert!(one.contains(ip("192.0.2.7")) && !one.contains(ip("192.0.2.8")));
        let v6: IpRange = "fd00::/8".parse().unwrap();
        assert!(v6.contains(ip("fd12::1")) && !v6.contains(ip("fe80::1")));
        assert!("::1".parse::<IpRange>().unwrap().contains(ip("::1")));
        assert!("0.0.0.0/0".parse::<IpRange>().unwrap().contains(ip("203.0.113.9")));
        assert_eq!("10.1.2.3/8".parse::<IpRange>().unwrap(), r, "the host bits are ignored");
        for bad in ["", "nas", "10.0.0.0/33", "::/129", "10.0.0.0/", "10.0.0/8", "10.0.0.0/x"] {
            assert!(bad.parse::<IpRange>().is_err(), "{bad:?}");
        }
        let list: Vec<IpRange> = serde_json::from_str(r#"["127.0.0.1", "172.16.0.0/12"]"#).unwrap();
        assert_eq!(list.len(), 2);
        assert!(serde_json::from_str::<Vec<IpRange>>(r#"["proxy"]"#).is_err());
    }

    #[test]
    fn client_addresses() {
        let with = |pairs: &[(&'static str, &'static str)]| {
            let mut h = HeaderMap::new();
            for &(k, v) in pairs {
                h.append(k, HeaderValue::from_static(v));
            }
            h
        };
        let proxies: Vec<IpRange> = vec!["127.0.0.1".parse().unwrap(), "10.0.0.0/8".parse().unwrap()];
        let xff = with(&[("x-forwarded-for", "198.51.100.4")]);
        assert_eq!(client_ip(ip("203.0.113.9"), &xff, &proxies), ip("203.0.113.9"), "a peer that is no proxy: its own address");
        assert_eq!(client_ip(ip("127.0.0.1"), &xff, &[]), ip("127.0.0.1"), "no trusted proxies: the peer");
        assert_eq!(client_ip(ip("127.0.0.1"), &xff, &proxies), ip("198.51.100.4"));
        assert_eq!(client_ip(ip("::ffff:127.0.0.1"), &xff, &proxies), ip("198.51.100.4"));
        assert_eq!(client_ip(ip("127.0.0.1"), &HeaderMap::new(), &proxies), ip("127.0.0.1"), "nothing forwarded");

        // The nearest address that is not a trusted proxy: the client wrote the others.
        let chain = with(&[("x-forwarded-for", "6.6.6.6, 198.51.100.4"), ("x-forwarded-for", "10.0.0.2")]);
        assert_eq!(client_ip(ip("127.0.0.1"), &chain, &proxies), ip("198.51.100.4"));
        let all_proxies = with(&[("x-forwarded-for", "10.0.0.3, 10.0.0.2")]);
        assert_eq!(client_ip(ip("127.0.0.1"), &all_proxies, &proxies), ip("10.0.0.3"));
        let unknown = with(&[("x-forwarded-for", "198.51.100.4, unknown, 10.0.0.2")]);
        assert_eq!(client_ip(ip("127.0.0.1"), &unknown, &proxies), ip("10.0.0.2"), "stops where it cannot read");
        let port = with(&[("x-forwarded-for", "198.51.100.4:4711")]);
        assert_eq!(client_ip(ip("127.0.0.1"), &port, &proxies), ip("198.51.100.4"));

        let forwarded = with(&[("forwarded", "for=198.51.100.4;proto=https, for=\"[2001:db8:cafe::17]:4711\";by=10.0.0.1")]);
        assert_eq!(client_ip(ip("127.0.0.1"), &forwarded, &proxies), ip("2001:db8:cafe::17"));
        let real_ip = with(&[("x-real-ip", "198.51.100.5")]);
        assert_eq!(client_ip(ip("10.9.9.9"), &real_ip, &proxies), ip("198.51.100.5"));
    }

    #[test]
    fn failures_count_per_address_or_ipv6_network() {
        assert_eq!(throttle_key(ip("198.51.100.4")), ip("198.51.100.4"));
        assert_eq!(throttle_key(ip("::ffff:198.51.100.4")), ip("198.51.100.4"));
        assert_eq!(throttle_key(ip("2001:db8:1:2:aaaa::1")), ip("2001:db8:1:2::"));
        assert_eq!(throttle_key(ip("2001:db8:1:2:bbbb::9")), throttle_key(ip("2001:db8:1:2:aaaa::1")));
        assert_ne!(throttle_key(ip("2001:db8:1:3::1")), throttle_key(ip("2001:db8:1:2::1")));
    }
}
