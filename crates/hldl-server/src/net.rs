//! Client address handling: trusted proxy CIDRs, `X-Forwarded-For`
//! resolution and the address key used by per-IP limits.

use std::{
    fmt,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    str::FromStr,
};

use axum::http::HeaderValue;

/// An IP network such as `10.0.0.0/8` or `::1/128`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Cidr {
    net: IpAddr,
    prefix: u8,
}

impl fmt::Debug for Cidr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.net, self.prefix)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CidrError;

impl fmt::Display for CidrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("expected an address or address/prefix")
    }
}

impl std::error::Error for CidrError {}

fn mask_v4(a: Ipv4Addr, prefix: u8) -> Ipv4Addr {
    let bits = u32::from(a);
    let mask = if prefix == 0 {
        0
    } else {
        u32::MAX << (32 - u32::from(prefix))
    };
    Ipv4Addr::from(bits & mask)
}

fn mask_v6(a: Ipv6Addr, prefix: u8) -> Ipv6Addr {
    let bits = u128::from(a);
    let mask = if prefix == 0 {
        0
    } else {
        u128::MAX << (128 - u32::from(prefix))
    };
    Ipv6Addr::from(bits & mask)
}

impl Cidr {
    /// True if `ip` (IPv4-mapped IPv6 counts as IPv4) is inside the network.
    #[must_use]
    pub fn contains(&self, ip: IpAddr) -> bool {
        match (self.net, canonical(ip)) {
            (IpAddr::V4(net), IpAddr::V4(a)) => mask_v4(a, self.prefix) == net,
            (IpAddr::V6(net), IpAddr::V6(a)) => mask_v6(a, self.prefix) == net,
            _ => false,
        }
    }
}

impl FromStr for Cidr {
    type Err = CidrError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (addr, prefix) = match s.trim().split_once('/') {
            Some((a, p)) => (a, Some(p)),
            None => (s.trim(), None),
        };
        let ip = canonical(addr.parse::<IpAddr>().map_err(|_| CidrError)?);
        let max = if ip.is_ipv4() { 32 } else { 128 };
        let prefix = match prefix {
            None => max,
            Some(p) => p
                .parse::<u8>()
                .ok()
                .filter(|p| *p <= max)
                .ok_or(CidrError)?,
        };
        let net = match ip {
            IpAddr::V4(a) => IpAddr::V4(mask_v4(a, prefix)),
            IpAddr::V6(a) => IpAddr::V6(mask_v6(a, prefix)),
        };
        Ok(Self { net, prefix })
    }
}

/// Loopback only.
#[must_use]
pub fn default_trusted_proxies() -> Vec<Cidr> {
    vec![
        Cidr {
            net: IpAddr::V4(Ipv4Addr::LOCALHOST),
            prefix: 32,
        },
        Cidr {
            net: IpAddr::V6(Ipv6Addr::LOCALHOST),
            prefix: 128,
        },
    ]
}

/// IPv4-mapped IPv6 addresses become IPv4.
#[must_use]
pub fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        IpAddr::V4(_) => ip,
    }
}

/// Key for per-IP limits. IPv6 clients are grouped by /56, the smallest
/// prefix commonly delegated to one customer, so rotating addresses inside
/// an allocation does not escape a limit.
#[must_use]
pub fn limiter_ip(ip: IpAddr) -> IpAddr {
    match canonical(ip) {
        IpAddr::V6(v6) => IpAddr::V6(mask_v6(v6, 56)),
        v4 @ IpAddr::V4(_) => v4,
    }
}

/// Most `X-Forwarded-For` entries examined.
const MAX_HOPS: usize = 32;

/// Resolves the client address. `X-Forwarded-For` is used only when
/// `trust_proxy` is on and the TCP peer is a trusted proxy; then the
/// rightmost entry that is not itself a trusted proxy is the client.
pub fn client_ip<'a>(
    peer: IpAddr,
    forwarded_for: impl DoubleEndedIterator<Item = &'a HeaderValue>,
    trust_proxy: bool,
    trusted: &[Cidr],
) -> IpAddr {
    let peer = canonical(peer);
    let is_trusted = |ip: IpAddr| trusted.iter().any(|c| c.contains(ip));
    if !trust_proxy || !is_trusted(peer) {
        return peer;
    }
    let mut leftmost = None;
    let mut hops = 0;
    for value in forwarded_for.rev() {
        let Ok(text) = value.to_str() else {
            return peer;
        };
        for entry in text.rsplit(',') {
            hops += 1;
            if hops > MAX_HOPS {
                return leftmost.unwrap_or(peer);
            }
            let Ok(ip) = entry.trim().parse::<IpAddr>() else {
                // A malformed hop: nothing to its left can be trusted.
                return leftmost.unwrap_or(peer);
            };
            let ip = canonical(ip);
            if !is_trusted(ip) {
                return ip;
            }
            leftmost = Some(ip);
        }
    }
    leftmost.unwrap_or(peer)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn hv(s: &'static str) -> HeaderValue {
        HeaderValue::from_static(s)
    }

    #[test]
    fn cidr_parse_and_contains() {
        let c: Cidr = "10.1.2.3/8".parse().unwrap();
        assert!(c.contains(ip("10.200.0.1")));
        assert!(!c.contains(ip("11.0.0.1")));
        assert!(c.contains(ip("::ffff:10.0.0.9")));
        let single: Cidr = "192.0.2.7".parse().unwrap();
        assert!(single.contains(ip("192.0.2.7")) && !single.contains(ip("192.0.2.8")));
        let v6: Cidr = "2001:db8::/32".parse().unwrap();
        assert!(v6.contains(ip("2001:db8:ffff::1")));
        assert!(!v6.contains(ip("2001:db9::1")));
        assert!(!v6.contains(ip("10.0.0.1")));
        let all: Cidr = "0.0.0.0/0".parse().unwrap();
        assert!(all.contains(ip("8.8.8.8")));
        for bad in ["", "10.0.0.0/33", "::/129", "nope/8", "10.0.0.0/x"] {
            assert!(bad.parse::<Cidr>().is_err(), "{bad}");
        }
    }

    #[test]
    fn ipv6_grouped_by_slash_56() {
        assert_eq!(
            limiter_ip(ip("2001:db8:1:2ff::1")),
            limiter_ip(ip("2001:db8:1:200::9"))
        );
        assert_ne!(
            limiter_ip(ip("2001:db8:1:200::1")),
            limiter_ip(ip("2001:db8:1:300::1"))
        );
        assert_eq!(limiter_ip(ip("::ffff:10.0.0.1")), ip("10.0.0.1"));
        assert_eq!(limiter_ip(ip("10.0.0.1")), ip("10.0.0.1"));
    }

    #[test]
    fn forwarded_for_only_from_trusted_peers() {
        let trusted = vec!["10.0.0.0/8".parse().unwrap(), "127.0.0.1".parse().unwrap()];
        let xff = [hv("1.1.1.1, 203.0.113.5, 10.0.0.2")];
        // Untrusted peer: header ignored.
        assert_eq!(
            client_ip(ip("198.51.100.1"), xff.iter(), true, &trusted),
            ip("198.51.100.1")
        );
        // Trust disabled.
        assert_eq!(
            client_ip(ip("127.0.0.1"), xff.iter(), false, &trusted),
            ip("127.0.0.1")
        );
        // Trusted peer: skip trusted hops from the right.
        assert_eq!(
            client_ip(ip("127.0.0.1"), xff.iter(), true, &trusted),
            ip("203.0.113.5")
        );
        // Several header lines are one list.
        let split = [hv("1.1.1.1"), hv("203.0.113.6, 10.0.0.3")];
        assert_eq!(
            client_ip(ip("10.9.9.9"), split.iter(), true, &trusted),
            ip("203.0.113.6")
        );
        // Malformed hop stops the walk.
        let bad = [hv("1.1.1.1, garbage, 10.0.0.2")];
        assert_eq!(
            client_ip(ip("127.0.0.1"), bad.iter(), true, &trusted),
            ip("10.0.0.2")
        );
        // No header.
        let none: [HeaderValue; 0] = [];
        assert_eq!(
            client_ip(ip("127.0.0.1"), none.iter(), true, &trusted),
            ip("127.0.0.1")
        );
    }
}
