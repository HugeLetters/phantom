//! The addresses of this machine's network interfaces.

use std::net::{Ipv4Addr, Ipv6Addr};

use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_FRIENDLY_NAME, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses,
    IF_TYPE_PPP, IF_TYPE_PROP_VIRTUAL, IF_TYPE_TUNNEL, IP_ADAPTER_ADDRESSES_LH,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6};

use super::super::Interface;

/// Every address of this machine's network interfaces; none if it won't say.
pub fn interfaces() -> Vec<Interface> {
    let Some(list) = list() else { return Vec::new() };
    let mut found = Vec::new();
    let mut at = list.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    // SAFETY: each item is in the list, which lives till the end; the last one's `Next` is null.
    while let Some(adapter) = unsafe { at.as_ref() } {
        at = adapter.Next;
        let mut address = adapter.FirstUnicastAddress;
        // SAFETY: as above.
        while let Some(one) = unsafe { address.as_ref() } {
            address = one.Next;
            let socket = one.Address.lpSockaddr;
            // SAFETY: an address in the list, whose family says which it is.
            let ip = match unsafe { (*socket).sa_family } {
                AF_INET => Ipv4Addr::from(u32::from_be(unsafe { (*socket.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr })).into(),
                // SAFETY: as above.
                AF_INET6 => Ipv6Addr::from(unsafe { (*socket.cast::<SOCKADDR_IN6>()).sin6_addr.u.Byte }).into(),
                _ => continue,
            };
            found.push(Interface { ip, tunnel: is_tunnel(adapter.IfType) });
        }
    }
    found
}

/// Whether an adapter of this kind has only another end, as a VPN's has: Windows' own VPNs, and PPPoE as on Unix (PPP); WireGuard
/// and what's built on it, and OpenVPN's newer driver (a virtual one). OpenVPN's older one (TAP) says it's Ethernet, and is taken
/// for that, as a tap is on Unix.
fn is_tunnel(kind: u32) -> bool {
    matches!(kind, IF_TYPE_PPP | IF_TYPE_TUNNEL | IF_TYPE_PROP_VIRTUAL)
}

/// What Windows lists, each item pointing into the same buffer, which is as aligned as they are.
fn list() -> Option<Vec<u64>> {
    let skipped = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER | GAA_FLAG_SKIP_FRIENDLY_NAME;
    // What Microsoft says to begin with; it may grow between two asks.
    let mut len = 15_000;
    for _ in 0..5 {
        let mut buffer = vec![0u64; (len as usize).div_ceil(8)];
        // SAFETY: a buffer of at least the length told.
        let told = unsafe { GetAdaptersAddresses(AF_UNSPEC.into(), skipped, std::ptr::null(), buffer.as_mut_ptr().cast(), &mut len) };
        match told {
            ERROR_SUCCESS => return Some(buffer),
            ERROR_BUFFER_OVERFLOW => {}
            _ => return None,
        }
    }
    None
}
