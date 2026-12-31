//! What we know about each network: its devices, their doors, and what a person said about them.
//! Events go in, and a report for the app and the command line comes out.

use crate::say;
use event::{Door, Event, Fact, Forward, Mac, Program, Source, Words};
use link::{Card, Level, Line, Report};
use network::Network;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Write};
use std::net::Ipv4Addr;
use std::path::Path;

/// Somebody on the network can make up devices, names and services without end.
const MOST_DEVICES: usize = 4096;
const MOST_NETWORKS: usize = 200;
const MOST_OFFERS: usize = 50;
const MOST_EARLY: usize = 5000;
const FORMAT: u32 = 1;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct List {
    format: u32,
    networks: BTreeMap<String, Place>,
    #[serde(skip)]
    here: Vec<Program>,
    /// What was said by an address of which we don't know the device yet.
    #[serde(skip)]
    early: Vec<Fact>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Place {
    allowed: Option<bool>,
    devices: BTreeMap<Mac, Device>,
    /// `None` before we asked. Then what the router answered, if it did.
    forwards: Option<Option<Vec<Forward>>>,
    /// Lines of which a person said that they are fine.
    fine: BTreeSet<String>,
    /// When the last look that came to its end began and ended. Who didn't answer since then is away.
    began: u64,
    ended: Option<u64>,
    /// When the one that is going on now began.
    #[serde(skip)]
    now: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Device {
    ips: BTreeSet<Ipv4Addr>,
    names: BTreeMap<Source, Words>,
    offers: BTreeSet<Words>,
    doors: Vec<Door>,
    doors_at: u64,
    first: u64,
    last: u64,
    known: bool,
    given: Option<Words>,
}

/// As long as we can't tell which network this is, because the system hides the router's hardware address.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Hidden {
    #[default]
    Ask,
    /// A person said yes, and now the system may ask for its own permission.
    Waiting,
    /// It still hides everything.
    Blocked,
    Refused,
}

impl List {
    /// Nothing there is a fresh start. Something that we can't read is kept aside, and never overwritten.
    pub fn load(home: &Path) -> List {
        let file = home.join("list.json");
        let list = fs::read(&file).ok().map(|text| serde_json::from_slice::<List>(&text));
        match list {
            Some(Ok(list)) if list.format == FORMAT => list,
            Some(_) => {
                let _ = fs::rename(&file, home.join("list.unreadable.json"));
                List { format: FORMAT, ..List::default() }
            }
            None => List { format: FORMAT, ..List::default() },
        }
    }

    // ponytail: one file, written whole. SQLite when step 2 keeps a history of alerts.
    pub fn save(&self, home: &Path) -> io::Result<()> {
        let new = home.join("list.json.new");
        let mut file = fs::File::create(&new)?;
        file.write_all(&serde_json::to_vec(self)?)?;
        file.sync_all()?;
        fs::rename(new, home.join("list.json"))
    }

    pub fn allowed(&self, network: &str) -> Option<bool> {
        self.networks.get(network)?.allowed
    }

    pub fn allow(&mut self, network: &str, yes: bool) {
        if self.networks.len() < MOST_NETWORKS || self.networks.contains_key(network) {
            self.networks.entry(network.into()).or_default().allowed = Some(yes);
        }
    }

    pub fn begin(&mut self, network: &str, now: u64) {
        self.early.clear();
        if let Some(place) = self.networks.get_mut(network) {
            place.now = now;
        }
    }

    pub fn end(&mut self, network: &str, now: u64) {
        if let Some(place) = self.networks.get_mut(network) {
            place.began = place.now;
            place.ended = Some(now);
        }
    }

    pub fn looked_at(&self, network: &str) -> Option<u64> {
        self.networks.get(network)?.ended
    }

    /// When we last knocked at the doors of each device.
    pub fn doors_at(&self, network: &str) -> BTreeMap<Mac, u64> {
        self.networks.get(network).map(|place| place.devices.iter().map(|(mac, device)| (*mac, device.doors_at)).collect()).unwrap_or_default()
    }

    pub fn add(&mut self, network: &str, event: Event) {
        self.fact(network, event.at, event.fact);
    }

    fn fact(&mut self, network: &str, at: u64, fact: Fact) {
        if let Fact::Here { programs } = fact {
            self.here = programs;
            return;
        }
        if self.networks.len() >= MOST_NETWORKS && !self.networks.contains_key(network) {
            return;
        }
        let place = self.networks.entry(network.into()).or_default();
        match fact {
            Fact::Device { mac, ip } => {
                if place.devices.len() >= MOST_DEVICES && !place.devices.contains_key(&mac) {
                    return;
                }
                // An address belongs to one device. Whoever had it before has moved.
                for other in place.devices.iter_mut().filter(|(other, _)| **other != mac) {
                    other.1.ips.remove(&ip);
                }
                let device = place.devices.entry(mac).or_insert_with(|| Device { first: at, ..Device::default() });
                if device.last < place.now {
                    device.ips.clear();
                }
                device.last = at;
                if device.ips.len() < 16 {
                    device.ips.insert(ip);
                }
                let (now, later) = std::mem::take(&mut self.early).into_iter().partition(|fact| matches!(fact, Fact::Name { ip: of, .. } | Fact::Offers { ip: of, .. } if *of == ip));
                self.early = later;
                for fact in now {
                    self.fact(network, at, fact);
                }
            }
            Fact::Doors { mac, open } => {
                if let Some(device) = place.devices.get_mut(&mac) {
                    device.doors = open;
                    device.doors_at = at;
                }
            }
            Fact::Forwards { list } => place.forwards = Some(list),
            Fact::Name { ip, .. } | Fact::Offers { ip, .. } => {
                let Some(device) = place.devices.values_mut().find(|device| device.ips.contains(&ip)) else {
                    if self.early.len() < MOST_EARLY {
                        self.early.push(fact);
                    }
                    return;
                };
                match fact {
                    Fact::Name { source, name, .. } => {
                        device.names.insert(source, name);
                    }
                    Fact::Offers { service, .. } if device.offers.len() < MOST_OFFERS => {
                        device.offers.insert(service);
                    }
                    _ => {}
                }
            }
            Fact::Here { .. } => {}
        }
    }

    /// "I know this one", or not after all. False if there is no such device or line.
    pub fn know(&mut self, network: &Network, id: &str, known: bool, name: Option<&str>) -> bool {
        let Some(key) = network.id() else { return false };
        if let Ok(mac) = id.parse::<Mac>() {
            let Some(device) = self.networks.get_mut(&key).and_then(|place| place.devices.get_mut(&mac)) else { return false };
            device.known = known;
            if let Some(name) = name {
                device.given = Words::new(name).some();
            }
            return true;
        }
        let (inside, here) = self.both(network);
        let empty = Vec::new();
        let place = self.networks.get(&key);
        let doors = place.map_or(empty, |place| place.devices.iter().flat_map(|(mac, device)| device.lines(*mac, place)).collect());
        let exists = inside.iter().chain(&here).chain(&doors).any(|line| line.id.as_deref() == Some(id));
        let Some(place) = self.networks.get_mut(&key).filter(|_| exists) else { return false };
        if known { place.fine.insert(id.into()) } else { place.fine.remove(id) };
        true
    }

    /// What the router lets in, and what waits for calls on this computer.
    fn both(&self, network: &Network) -> (Vec<Line>, Vec<Line>) {
        let place = network.id().and_then(|id| self.networks.get(&id));
        let judge = |line, id| judge(line, id, place);
        let inside = match place.and_then(|place| place.forwards.as_ref().map(|forwards| (place, forwards))) {
            None => Vec::new(),
            Some((_, None)) => vec![say::no_forwards(false)],
            Some((_, Some(list))) if list.is_empty() => vec![say::no_forwards(true)],
            Some((place, Some(list))) => list
                .iter()
                .map(|forward| {
                    let device = place.devices.iter().find(|(_, device)| device.ips.contains(&forward.to));
                    let name = if forward.to == network.ip { "this computer".into() } else { device.map_or_else(|| forward.to.to_string(), |(mac, device)| format!("“{}”", device.title(*mac, network))) };
                    judge(say::forward(forward, &name), format!("forward {} {} {}:{}", if forward.tcp { "tcp" } else { "udp" }, forward.outside, forward.to, forward.inside))
                })
                .collect(),
        };
        let mut here: Vec<(bool, Line)> = Vec::new();
        for program in &self.here {
            let line = judge(say::program(program), format!("here {} {}", program.port, program.name));
            // One line for a program with many ports, unless a person has to judge one of them.
            match here.iter_mut().find(|(_, other)| line.id.is_none() && other.id.is_none() && other.text == line.text) {
                Some((_, other)) => other.details = format!("{}, {}", other.details, line.details.replacen("Port ", "", 1)),
                None => here.push((!program.everyone, line)),
            }
        }
        here.sort_by_key(|(own, line)| (std::cmp::Reverse(line.level), *own));
        (inside, here.into_iter().map(|(_, line)| line).collect())
    }

    pub fn report(&self, network: Option<&Network>, looking: bool, hidden: Hidden, now: u64) -> Report {
        let Some(network) = network else {
            return Report { headline: say::NO_NETWORK.into(), looking, ..Report::default() };
        };
        let id = network.id();
        let empty = Place::default();
        let place = id.as_ref().and_then(|id| self.networks.get(id)).unwrap_or(&empty);
        let mut devices: Vec<Card> = place.devices.iter().map(|(mac, device)| device.card(*mac, network, place, now)).collect();
        // The ones that nobody knows yet on top, and among them those with a door that somebody should look at.
        let risky = |card: &Card| card.lines.iter().any(|line| line.level == Level::Look);
        devices.sort_by_cached_key(|card| (card.known, !card.present, !risky(card), card.title.to_lowercase(), card.id.clone()));
        let (inside, here) = self.both(network);

        let router = network.router.map(|(ip, mac)| match mac.and_then(network::maker) {
            Some(maker) => format!(", behind the router {ip} ({maker})"),
            None => format!(", behind the router {ip}"),
        });
        let allowed = place.allowed == Some(true) && !network.is_too_large();
        let ask = if id.is_some() { place.allowed.is_none() } else { matches!(hidden, Hidden::Ask | Hidden::Blocked) };
        let question = (ask && !network.is_too_large()).then(|| say::question(&network.range(), network.size(), place.devices.len()));
        let new = devices.iter().filter(|card| !card.known).count();
        let doors = inside.iter().chain(&here).chain(devices.iter().flat_map(|card| &card.lines)).filter(|line| line.level == Level::Look).count();
        let (level, headline) = if id.is_none() && hidden == Hidden::Waiting {
            (Level::Look, say::PERMISSION.into())
        } else if id.is_none() && hidden == Hidden::Blocked {
            (Level::Look, say::HIDDEN.into())
        } else if question.is_some() {
            (Level::Look, say::WAITING.into())
        } else if looking && place.ended.is_none() {
            (Level::Fine, say::LOOKING.into())
        } else if new + doors > 0 {
            (Level::Look, say::headline(new, doors))
        } else if network.is_too_large() {
            (Level::Fine, say::TOO_LARGE.into())
        } else if !allowed {
            (Level::Fine, say::LISTENING.into())
        } else {
            (Level::Fine, say::FINE.into())
        };
        let network = link::Network { id: id.unwrap_or_default(), name: format!("{}{}{}", network.range(), router.unwrap_or_default(), if question.is_none() && !allowed { say::ONLY_LISTENING } else { "" }), question, allowed };
        Report { number: 0, level, headline, network: Some(network), looking, devices, inside, here }
    }
}

/// A line that worries gets an id, so that a person can say that it is fine.
fn judge(mut line: Line, id: String, place: Option<&Place>) -> Line {
    if line.level == Level::Look {
        if place.is_some_and(|place| place.fine.contains(&id)) {
            line.level = Level::Fine;
        }
        line.id = Some(id);
    }
    line
}

impl Device {
    /// Its open doors, the worrying ones on top.
    fn lines(&self, mac: Mac, place: &Place) -> Vec<Line> {
        let mut lines: Vec<_> = self.doors.iter().map(|door| judge(say::open_door(door.port, door.says.as_ref().map(Words::as_str)), format!("door {mac} {}", door.port), Some(place))).collect();
        lines.sort_by_key(|line| std::cmp::Reverse(line.level));
        lines
    }

    fn is_router(&self, mac: Mac, network: &Network) -> bool {
        network.router.is_some_and(|(ip, its)| its == Some(mac) || self.ips.contains(&ip))
    }

    fn kind(&self, mac: Mac, network: &Network) -> &'static str {
        let offers: Vec<_> = self.offers.iter().map(Words::as_str).collect();
        let doors: Vec<_> = self.doors.iter().map(|door| door.port).collect();
        say::kind(&offers.join(" "), &doors, self.is_router(mac, network), mac.is_made_up())
    }

    fn title(&self, mac: Mac, network: &Network) -> String {
        if let Some(name) = self.given.as_ref().or_else(|| self.names.values().next()) {
            return name.to_string();
        }
        if network.mac == Some(mac) {
            return "This computer".into();
        }
        match (self.kind(mac, network), network::maker(mac)) {
            ("Device", None) => "Unknown device".into(),
            (kind, None) => kind.into(),
            (kind, Some(maker)) => format!("{kind} by {maker}"),
        }
    }

    fn card(&self, mac: Mac, network: &Network, place: &Place, now: u64) -> Card {
        let (own, present) = (network.mac == Some(mac), self.last >= place.began);
        let kind = self.kind(mac, network);
        let about = match network::maker(mac) {
            _ if own => "The one that Watchling runs on".to_string(),
            Some(maker) => format!("{kind}, made by {maker}"),
            None if mac.is_made_up() => format!("{kind}. {}", say::MADE_UP),
            None => format!("{kind}, maker unknown"),
        };
        let ips: Vec<_> = self.ips.iter().map(Ipv4Addr::to_string).collect();
        let seen = if present { "here now".to_string() } else { format!("last seen {}", say::ago(now.saturating_sub(self.last))) };
        Card {
            id: mac.to_string(),
            title: self.title(mac, network),
            about,
            details: format!("{} · {mac} · first seen {} · {seen}", if ips.is_empty() { "no address".into() } else { ips.join(", ") }, say::ago(now.saturating_sub(self.first))),
            known: self.known || own,
            own,
            present,
            lines: self.lines(mac, place),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAMERA: Mac = Mac([0x50, 0xa6, 0xd8, 0, 0, 7]);
    const ROUTER: Mac = Mac([0x50, 0xa6, 0xd8, 0, 0, 1]);

    fn home() -> Network {
        Network { interface: "en0".into(), ip: Ipv4Addr::new(192, 168, 1, 12), mac: Some(Mac([0x50, 0xa6, 0xd8, 0, 0, 12])), prefix: 24, router: Some((Ipv4Addr::new(192, 168, 1, 1), Some(ROUTER))) }
    }

    fn at(at: u64, fact: Fact) -> Event {
        Event { format: event::FORMAT, at, machine: "test".into(), fact }
    }

    fn ip(last: u8) -> Ipv4Addr {
        Ipv4Addr::new(192, 168, 1, last)
    }

    fn filled() -> (List, Network, String) {
        let (mut list, home) = (List { format: FORMAT, ..List::default() }, home());
        let id = home.id().unwrap();
        list.allow(&id, true);
        list.begin(&id, 100);
        for fact in [
            // The name comes before we know who has that address.
            Fact::Name { ip: ip(7), source: Source::Announced, name: Words::new("Hall") },
            Fact::Device { mac: CAMERA, ip: ip(7) },
            Fact::Device { mac: ROUTER, ip: ip(1) },
            Fact::Device { mac: home.mac.unwrap(), ip: home.ip },
            Fact::Doors { mac: CAMERA, open: vec![Door { port: 80, says: None }, Door { port: 554, says: None }] },
            Fact::Forwards { list: Some(vec![Forward { outside: 8554, to: ip(7), inside: 554, tcp: true, asked_by: Words::new("cam") }]) },
            Fact::Here { programs: vec![Program { port: 9999, name: Words::new("own"), everyone: false }, Program { port: 5432, name: Words::new("postgres"), everyone: true }] },
        ] {
            list.add(&id, at(100, fact));
        }
        list.end(&id, 110);
        (list, home, id)
    }

    #[test]
    fn a_home_with_a_camera() {
        let (mut list, home, _) = filled();
        let report = list.report(Some(&home), false, Hidden::Ask, 160);
        assert_eq!(report.headline, "Look at this: 2 new devices and 3 doors to check");
        let camera = &report.devices[0];
        assert_eq!((camera.title.as_str(), camera.about.as_str(), camera.known, camera.present), ("Hall", "Camera, made by Apple, Inc.", false, true));
        assert_eq!(camera.lines[0].level, Level::Look, "the video before the page");
        assert_eq!(camera.details, "192.168.1.7 · 50:a6:d8:00:00:07 · first seen 1 minute ago · here now");
        assert!(report.inside[0].text.contains("“Hall”"));
        assert!(report.here[0].text.starts_with("postgres: a database"));

        for id in [camera.id.clone(), ROUTER.to_string()] {
            assert!(list.know(&home, &id, true, None), "{id}");
        }
        // Whoever knows the camera hasn't said yet that its open door is fine.
        assert_eq!(list.report(Some(&home), false, Hidden::Ask, 160).headline, "Look at this: 3 doors to check");
        for id in [camera.lines[0].id.clone().unwrap(), report.inside[0].id.clone().unwrap(), report.here[0].id.clone().unwrap()] {
            assert!(list.know(&home, &id, true, None), "{id}");
        }
        assert_eq!(list.report(Some(&home), false, Hidden::Ask, 160).headline, "All fine");
        assert!(!list.know(&home, "02:00:00:00:00:99", true, None) && !list.know(&home, "here 1 x", true, None));
        // Taken back.
        assert!(list.know(&home, &camera.id, false, Some("  My\ncamera ")));
        assert_eq!(list.report(Some(&home), false, Hidden::Ask, 160).devices[0].title, "My camera");
    }

    #[test]
    fn asks_first_and_again_elsewhere() {
        let (list, home, _) = filled();
        assert!(list.report(Some(&home), false, Hidden::Ask, 160).network.unwrap().question.is_none());
        let cafe = Network { router: Some((ip(1), Some(Mac([0x50, 0xa6, 0xd8, 9, 9, 9])))), ..home.clone() };
        let report = list.report(Some(&cafe), false, Hidden::Ask, 160);
        assert!(!report.network.as_ref().unwrap().allowed && report.network.unwrap().question.is_some());
        assert!(report.devices.is_empty(), "nothing from home shows up in the café");
        // The system hides the router: we ask, but nothing that a person said for another network counts here.
        let unknown = Network { router: Some((ip(1), None)), ..home.clone() };
        for (hidden, asks) in [(Hidden::Ask, true), (Hidden::Waiting, false), (Hidden::Blocked, true), (Hidden::Refused, false)] {
            let its = list.report(Some(&unknown), false, hidden, 160).network.unwrap();
            assert_eq!((its.question.is_some(), its.allowed, its.id.as_str()), (asks, false, ""));
        }
        let large = Network { prefix: 16, ..home.clone() };
        assert!(!list.report(Some(&large), false, Hidden::Ask, 160).network.unwrap().allowed);
        // After a no, it says so all the time.
        let mut list = list;
        list.allow(&home.id().unwrap(), false);
        assert!(list.report(Some(&home), false, Hidden::Ask, 160).network.unwrap().name.ends_with(say::ONLY_LISTENING));
        assert_eq!(list.report(None, false, Hidden::Ask, 160).headline, say::NO_NETWORK);
    }

    #[test]
    fn addresses_move_and_devices_leave() {
        let (mut list, home, id) = filled();
        let phone = Mac([0x5e, 0, 0, 0, 0, 3]);
        list.begin(&id, 200);
        assert!(list.report(Some(&home), true, Hidden::Ask, 200).devices.iter().all(|card| card.present), "nobody is away only because we are looking");
        list.add(&id, at(200, Fact::Device { mac: phone, ip: ip(7) }));
        list.end(&id, 210);
        let report = list.report(Some(&home), false, Hidden::Ask, 86400 * 2 + 100);
        let of = |mac: Mac| report.devices.iter().find(|card| card.id == mac.to_string()).unwrap().clone();
        assert!(!of(CAMERA).present && of(CAMERA).details.starts_with("no address") && of(CAMERA).details.ends_with("last seen 2 days ago"));
        assert_eq!(of(phone).title, "Phone or tablet, most likely");
        assert_eq!(report.devices[0].id, phone.to_string(), "new and here comes first");
    }

    #[test]
    fn a_flood_of_devices_and_names() {
        let (mut list, home, id) = filled();
        for n in 0..6_000u32 {
            let [_, a, b, c] = n.to_be_bytes();
            list.add(&id, at(300, Fact::Device { mac: Mac([0x52, 0, 0, a, b, c]), ip: ip((n % 200) as u8 + 20) }));
            list.add(&id, at(300, Fact::Name { ip: ip(250), source: Source::Page, name: Words::new(&n.to_string()) }));
            list.add(&id, at(300, Fact::Offers { ip: ip(1), service: Words::new(&n.to_string()) }));
        }
        assert!(list.networks[&id].devices.len() <= MOST_DEVICES && list.early.len() <= MOST_EARLY && list.networks[&id].devices[&ROUTER].offers.len() <= MOST_OFFERS);
        assert!(list.report(Some(&home), false, Hidden::Ask, 300).devices.len() <= MOST_DEVICES);
    }

    #[test]
    fn survives_a_restart_and_a_broken_file() {
        let folder = std::env::temp_dir().join(format!("wl-list-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (mut list, home, _) = filled();
        list.know(&home, &CAMERA.to_string(), true, Some("Hall camera"));
        list.save(&folder).unwrap();
        let again = List::load(&folder).report(Some(&home), false, Hidden::Ask, 160);
        assert_eq!(again.devices.iter().find(|card| card.known && card.id == CAMERA.to_string()).unwrap().title, "Hall camera");
        fs::write(folder.join("list.json"), "{\"format\":1,\"netw").unwrap();
        assert!(List::load(&folder).networks.is_empty());
        assert!(folder.join("list.unreadable.json").exists(), "kept, so that nothing is lost");
        fs::remove_dir_all(folder).unwrap();
    }
}
