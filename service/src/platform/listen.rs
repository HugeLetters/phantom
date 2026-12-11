//! The address the service listens on (#1157, item 9). `[::]` takes IPv6 and, as librqbit asks for
//! a dual-stack socket (`request_dualstack`, `IPV6_V6ONLY` off), IPv4 peers too, as IPv4-mapped
//! addresses: that stays. A kernel with IPv6 off can't bind it at all, and the service didn't start;
//! there it listens on `0.0.0.0`.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpListener};
use std::sync::OnceLock;

/// The unspecified address to listen on: `[::]` where IPv6 works, else `0.0.0.0`. Asked once.
pub fn any_address() -> IpAddr {
    static ADDRESS: OnceLock<IpAddr> = OnceLock::new();
    *ADDRESS.get_or_init(|| pick(TcpListener::bind((Ipv6Addr::UNSPECIFIED, 0)).is_ok()))
}

/// Whether [`any_address`] is IPv4 only: librqbit then must not ask for IPv6 either (its DHT does).
pub fn ipv4_only() -> bool {
    any_address().is_ipv4()
}

fn pick(ipv6_works: bool) -> IpAddr {
    if ipv6_works { Ipv6Addr::UNSPECIFIED.into() } else { Ipv4Addr::UNSPECIFIED.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_ipv6_it_is_ipv4() {
        assert_eq!(pick(false), IpAddr::from(Ipv4Addr::UNSPECIFIED));
        assert_eq!(pick(true), IpAddr::from(Ipv6Addr::UNSPECIFIED));
    }

    /// Where it's IPv6, it takes IPv4 peers too (as the dual-stack socket librqbit asks for does).
    #[test]
    fn an_address_it_gives_can_be_bound() {
        let listener = TcpListener::bind((any_address(), 0)).unwrap();
        assert!(listener.local_addr().unwrap().ip().is_unspecified());
    }
}
