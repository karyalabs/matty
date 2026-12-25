//! Requests that reach only the public internet, for addresses that whoever
//! posts a message chooses and that load without a tap.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use url::{Host, Url};

use crate::{ApiError, Result};

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_documentation()
        || a == 0
        || a >= 240
        // Shared by a provider's customers, protocol use and benchmarks.
        || (a == 100 && (64..128).contains(&b))
        || (a, b, c) == (192, 0, 0)
        || (a == 198 && (b == 18 || b == 19)))
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let parts = ip.segments();
    if let Some(ip) = ip.to_ipv4_mapped() {
        return is_public_v4(ip);
    }
    if parts[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        // How a phone on an IPv6 network reaches the rest (NAT64).
        let [.., a, b, c, d] = ip.octets();
        return is_public_v4(Ipv4Addr::new(a, b, c, d));
    }
    // Global unicast, without tunnels to IPv4 (Teredo, 6to4) and examples.
    parts[0] & 0xe000 == 0x2000
        && parts[0] != 0x2002
        && !(parts[0] == 0x2001 && (parts[1] < 0x200 || parts[1] == 0xdb8))
}

fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => is_public_v6(ip),
    }
}

/// Refuses a `url` that names an address of this device or its network. A
/// name is checked by [`PublicNames`] as it is looked up.
pub(crate) fn check(url: &Url) -> Result<()> {
    let public = match url.host() {
        Some(Host::Ipv4(ip)) => is_public_v4(ip),
        Some(Host::Ipv6(ip)) => is_public_v6(ip),
        Some(Host::Domain(_)) => true,
        None => false,
    };
    public
        .then_some(())
        .ok_or_else(|| ApiError::InvalidUrl("not a public address".into()))
}

/// Looks names up, and leaves out the addresses that are not public. The
/// connection goes to what this answers, so a name cannot change in between.
pub(crate) struct PublicNames;

impl Resolve for PublicNames {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .filter(|address| is_public(address.ip()))
                .collect();
            if found.is_empty() {
                return Err("no public address".into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_addresses_pass() {
        let passes = |host: &str| check(&Url::parse(&format!("http://{host}/a.png")).unwrap());
        for host in [
            "93.184.216.34",
            "100.63.0.1",
            "172.32.0.1",
            "[2606:2800:220:1::1]",
            "[64:ff9b::5db8:d822]",
            "example.com",
        ] {
            assert!(passes(host).is_ok(), "{host}");
        }
        for host in [
            "127.0.0.1",
            "2130706433",
            "0x7f.1",
            "0.0.0.0",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "255.255.255.255",
            "[::1]",
            "[::]",
            "[::ffff:127.0.0.1]",
            "[64:ff9b::a00:1]",
            "[fe80::1]",
            "[fd00::1]",
            "[2002:7f00:1::1]",
            "[ff02::1]",
        ] {
            assert!(passes(host).is_err(), "{host}");
        }
    }
}
