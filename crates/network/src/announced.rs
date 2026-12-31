//! What devices announce by themselves (mDNS), such as "I am a printer, and my name is Printer in the office".

use crate::{Network, pause};
use event::{Fact, Source, Words};
use mdns_sd::{IfKind, Receiver, ResolvedService, ServiceDaemon, ServiceEvent};
use std::collections::BTreeSet;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// Asks which kinds of services there are.
const KINDS: &str = "_services._dns-sd._udp.local.";
/// A normal home has about 20. Whoever announces more doesn't fill our memory.
const MOST_KINDS: usize = 100;
const MOST_FACTS: usize = 5000;

pub fn listen(network: &Network, stop: &AtomicBool, sink: &(dyn Fn(Fact) + Sync)) {
    let Ok(daemon) = ServiceDaemon::new() else { return };
    // Only the network that a person allowed.
    let ours = daemon.disable_interface(IfKind::All).and_then(|()| daemon.enable_interface(IfKind::Addr(network.ip.into())));
    if let (Ok(()), Ok(kinds)) = (ours, daemon.browse(KINDS)) {
        let mut open: Vec<Receiver<ServiceEvent>> = Vec::new();
        let (mut known, mut told) = (BTreeSet::new(), 0);
        for _ in 0..32 {
            pause(Duration::from_millis(250), stop);
            for event in kinds.try_iter() {
                if let ServiceEvent::ServiceFound(_, kind) = event
                    && known.len() < MOST_KINDS
                    && known.insert(kind.clone())
                    && let Ok(more) = daemon.browse(&kind)
                {
                    open.push(more);
                }
            }
            for event in open.iter().flat_map(|receiver| receiver.try_iter()) {
                if let ServiceEvent::ServiceResolved(service) = event && told < MOST_FACTS {
                    told += tell(network, &service, sink);
                }
            }
        }
    }
    let _ = daemon.shutdown();
}

fn tell(network: &Network, service: &ResolvedService, sink: &(dyn Fn(Fact) + Sync)) -> usize {
    let kind = service.get_primary_type().trim_end_matches(".local.").to_string();
    let host = service.get_hostname().trim_end_matches('.').trim_end_matches(".local").to_string();
    // "Living room" of "Living room._airplay._tcp.local." is better than "Living-room" as the name of the host.
    let own = service.get_fullname().strip_suffix(service.get_primary_type()).map(|name| mdns_sd::instance_name_unescaped(name.trim_end_matches('.')).to_string());
    let name = own.filter(|name| is_for_people(name)).unwrap_or(host);
    let mut told = 0;
    for ip in service.get_addresses_v4().into_iter().filter(|ip| network.has(*ip)) {
        sink(Fact::Offers { ip, service: Words::new(&kind) });
        if let Some(name) = Words::new(&name).some() {
            sink(Fact::Name { ip, source: Source::Announced, name });
        }
        told += 2;
    }
    told
}

/// Many use a number as the name of a service: `1A2B3C4D5E6F@Living room`, or `70-35-60-63.1 Office`.
fn is_for_people(name: &str) -> bool {
    let letters = name.chars().filter(|c| c.is_alphabetic()).count();
    letters > 2 && letters * 2 > name.chars().count() && !name.contains('@') && !name.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_for_people() {
        for (name, is) in [("Living room", true), ("Küche", true), ("1A2B3C4D5E6F@Living room", false), ("70-35-60-63.1", false), ("deadbeefcafe", false), ("", false), ("客厅电视", true)] {
            assert_eq!(is_for_people(name), is, "{name}");
        }
    }
}
