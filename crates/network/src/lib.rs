//! Which devices are on the network that this computer is in, which doors they leave open, and what the router lets in.
//!
//! The rules here are about safety, for us and for the devices:
//! - Nothing is sent before a person allowed it for this network. The caller checks that, see [`look`].
//! - We only talk to addresses of this network, whatever a device tells us.
//! - Slowly, and one question at a time for each device. Old ones can stop from too many at once.
//! - We never try a password.

mod announced;
pub mod doors;
mod here;
mod neighbours;
mod upnp;
mod web;

pub use here::programs;
pub use neighbours::neighbours;

use event::{Fact, Mac};
use std::net::{Ipv4Addr, TcpStream, UdpSocket};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

/// More than this, and we only listen. A home has 256.
pub const MOST_ADDRESSES: u32 = 1024;
/// At how many devices we knock at the same time.
const AT_ONCE: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    pub interface: String,
    pub ip: Ipv4Addr,
    pub mac: Option<Mac>,
    pub prefix: u8,
    pub router: Option<(Ipv4Addr, Option<Mac>)>,
}

impl Network {
    /// The one that leads to the Internet, if it is one of those that homes and offices use.
    pub fn current() -> Option<Network> {
        let main = netdev::get_default_interface().ok()?;
        let net = main.ipv4.iter().find(|net| net.addr().is_private())?;
        let router = main.gateway.as_ref().and_then(|gateway| Some((*gateway.ipv4.first()?, Some(Mac(gateway.mac_addr.octets())).filter(|mac| mac.is_one_device()))));
        let mut network = Network { interface: main.name.clone(), ip: net.addr(), mac: main.mac_addr.map(|mac| Mac(mac.octets())).filter(|mac| mac.is_one_device()), prefix: net.prefix_len(), router };
        // On a Mac, only the list of neighbours tells the router's hardware address.
        if let Some((ip, None)) = network.router {
            network.router = Some((ip, neighbours(&network).into_iter().find(|(its, _)| *its == ip).map(|(_, mac)| mac)));
        }
        Some(network)
    }

    /// Another router is another network, even if the addresses are the same. `None` as long as we don't know the router.
    pub fn id(&self) -> Option<String> {
        self.router.and_then(|(_, mac)| mac).map(|mac| format!("{} {}", self.range(), mac))
    }

    pub fn range(&self) -> String {
        format!("{}/{}", Ipv4Addr::from(self.first()), self.prefix)
    }

    fn mask(&self) -> u32 {
        u32::MAX.checked_shl(32 - u32::from(self.prefix.min(32))).unwrap_or(0)
    }

    fn first(&self) -> u32 {
        u32::from(self.ip) & self.mask()
    }

    fn last(&self) -> u32 {
        self.first() | !self.mask()
    }

    /// How many devices could be in it.
    pub fn size(&self) -> u32 {
        (self.last() - self.first()).saturating_sub(1)
    }

    pub fn is_too_large(&self) -> bool {
        self.size() > MOST_ADDRESSES
    }

    /// Whether a device can have this address here. Everything that we send to a single device goes through this question. Only calls
    /// to the whole network don't: mDNS, UPnP, and the empty word in `greet`.
    pub fn has(&self, ip: Ipv4Addr) -> bool {
        self.first() < u32::from(ip) && u32::from(ip) < self.last()
    }

    fn addresses(&self) -> impl Iterator<Item = Ipv4Addr> {
        (self.first() + 1..self.last().max(self.first() + 1)).map(Ipv4Addr::from).filter(|ip| *ip != self.ip)
    }
}

/// A first word, right after a person said yes, for a system that doesn't tell us the router's hardware address. Without
/// that address, we can't tell this network from another one.
pub fn greet(network: &Network) {
    if !cfg!(target_os = "macos") {
        // Before it can say something to the router, the system has to find out its hardware address.
        if let Some((ip, _)) = network.router.filter(|(ip, _)| network.has(*ip)) {
            let _ = TcpStream::connect_timeout(&(ip, 80).into(), Duration::from_secs(1));
        }
        return;
    }
    // A Mac knows the address, but hides it until a person allowed that in its own question. A word to the router doesn't
    // count: a router is often the DNS server too, and those are exempt. An empty word to all does, and is held back until the yes.
    // On a real Mac that wasn't enough either, so the window of the app asks as well. And a program without a signature from Apple
    // gets an empty list of neighbours even with the permission.
    // https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy
    if !network.is_too_large()
        && let Ok(socket) = UdpSocket::bind((network.ip, 0))
        && socket.set_broadcast(true).is_ok()
        // Connected first, as macOS writes into its log whether that worked.
        && socket.connect((Ipv4Addr::from(network.last()), 9)).is_ok()
    {
        let _ = socket.send(&[]);
    }
}

pub fn maker(mac: Mac) -> Option<&'static str> {
    if mac.is_made_up() { None } else { oui_data::lookup(&mac.to_string()).map(|found| found.organization()) }
}

/// Looks around once, and tells `sink` what it finds, as soon as it finds it. Only call this if a person allowed it
/// for this network. Ends early if `stop` says so. `doors` says at which devices to knock.
pub fn look(network: &Network, stop: &AtomicBool, doors: &(dyn Fn(Mac) -> bool + Sync), sink: &(dyn Fn(Fact) + Sync)) {
    thread::scope(|scope| {
        // These wait for answers most of the time.
        scope.spawn(|| announced::listen(network, stop, sink));
        let described = scope.spawn(|| upnp::search(network, stop).unwrap_or_default());

        neighbours::knock(network, stop);
        let found: Vec<_> = neighbours(network);
        for (ip, mac) in &found {
            sink(Fact::Device { mac: *mac, ip: *ip });
        }
        let described = described.join().unwrap_or_default();
        let forwards = Mutex::new(None);
        let next = Mutex::new(found.into_iter().filter(|(ip, _)| *ip != network.ip));
        thread::scope(|scope| {
            for _ in 0..AT_ONCE {
                scope.spawn(|| {
                    while !stop.load(Ordering::Relaxed) {
                        let Some((ip, mac)) = next.lock().unwrap_or_else(|e| e.into_inner()).next() else { break };
                        if let Some(urls) = described.get(&ip) {
                            let is_router = network.router.is_some_and(|(router, _)| router == ip);
                            if let Some(list) = upnp::ask(ip, urls, is_router, stop, sink) {
                                *forwards.lock().unwrap_or_else(|e| e.into_inner()) = Some(list);
                            }
                        }
                        if doors(mac) {
                            sink(Fact::Doors { mac, open: doors::open(ip, stop, &mut |name| sink(Fact::Name { ip, source: event::Source::Page, name })) });
                        }
                    }
                });
            }
        });
        // Stopped halfway, we don't know what the router would have said.
        if !stop.load(Ordering::Relaxed) {
            sink(Fact::Forwards { list: forwards.into_inner().unwrap_or_else(|e| e.into_inner()) });
        }
    });
}

/// Waits, but not longer than until we are told to stop.
fn pause(time: Duration, stop: &AtomicBool) {
    let step = Duration::from_millis(100);
    let mut left = time;
    while !left.is_zero() && !stop.load(Ordering::Relaxed) {
        let now = left.min(step);
        thread::sleep(now);
        left -= now;
    }
}

#[cfg(test)]
pub(crate) fn home() -> Network {
    Network { interface: "en0".into(), ip: Ipv4Addr::new(192, 168, 1, 12), mac: None, prefix: 24, router: Some((Ipv4Addr::new(192, 168, 1, 1), Some(Mac([2, 0, 0, 0, 0, 1])))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_addresses_of_this_network() {
        let home = home();
        assert_eq!((home.range().as_str(), home.size(), home.is_too_large()), ("192.168.1.0/24", 254, false));
        for (ip, has) in [([192, 168, 1, 1], true), ([192, 168, 1, 254], true), ([192, 168, 1, 0], false), ([192, 168, 1, 255], false), ([192, 168, 2, 1], false), ([8, 8, 8, 8], false), ([127, 0, 0, 1], false)] {
            assert_eq!(home.has(ip.into()), has, "{ip:?}");
        }
        assert_eq!(home.addresses().count(), 253, "all but ours");
        assert!(home.addresses().all(|ip| home.has(ip)));
        for (prefix, size) in [(0, u32::MAX - 1), (16, 65534), (22, 1022), (30, 2), (31, 0), (32, 0), (200, 0)] {
            let other = Network { prefix, ..home.clone() };
            assert_eq!(other.size(), size, "/{prefix}");
            assert!(other.is_too_large() || other.addresses().count() <= size as usize, "/{prefix}");
        }
    }

    #[test]
    fn another_router_is_another_network() {
        let home = home();
        let cafe = Network { router: Some((Ipv4Addr::new(192, 168, 1, 1), Some(Mac([2, 0, 0, 0, 0, 9])))), ..home.clone() };
        assert_ne!(home.id(), cafe.id());
        assert_eq!(Network { router: None, ..home }.id(), None);
    }

    #[test]
    fn makers() {
        assert_eq!(maker(Mac([0x50, 0xa6, 0xd8, 1, 2, 3])), Some("Apple, Inc."));
        assert_eq!(maker(Mac([0x52, 0xa6, 0xd8, 1, 2, 3])), None, "made up");
    }
}
