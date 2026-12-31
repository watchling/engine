//! What we know about each network: its devices, their doors, and what a person said about them.
//! Events go in, and a report for the app and the command line comes out.

use crate::say;
use event::{Door, Event, Fact, Forward, Mac, Program, Source, Words};
use link::{Card, Change, Kind, Level, Line, Page, Report, Todo, What};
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
const MOST_CHANGES: usize = 50;
/// More new devices than that get one line together.
const MOST_NEW: usize = 3;
const DAY: u64 = 86400;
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
    // ponytail: the last 50. The whole history comes with the alerts in step 2.
    #[serde(default)]
    changes: Vec<(u64, Changed)>,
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

/// What a person may like to read about later. Never who came home or left.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Changed {
    New(Mac),
    Named(Mac),
    Closed(Mac),
    /// The router doesn't let anybody in to this address any more.
    Shut(Ipv4Addr),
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
                // On the first evening, everything is new.
                if place.ended.is_some() && !place.devices.contains_key(&mac) {
                    place.changed(at, Changed::New(mac));
                }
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
                    let worries = |doors: &[Door]| doors.iter().filter(|door| say::door_todo(door.port, "").is_some()).count();
                    // Without any answer, it may only be asleep. That is no good news yet.
                    let closed = !open.is_empty() && worries(&open) < worries(&device.doors);
                    device.doors = open;
                    device.doors_at = at;
                    if closed {
                        place.changed(at, Changed::Closed(mac));
                    }
                }
            }
            Fact::Forwards { list } => {
                if let (Some(Some(old)), Some(new)) = (&place.forwards, &list) {
                    let shut: BTreeSet<_> = old.iter().map(|forward| forward.to).filter(|to| !new.iter().any(|forward| forward.to == *to)).collect();
                    shut.into_iter().for_each(|to| place.changed(at, Changed::Shut(to)));
                }
                place.forwards = Some(list);
            }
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
    pub fn know(&mut self, network: &Network, id: &str, known: bool, name: Option<&str>, now: u64) -> bool {
        let Some(key) = network.id() else { return false };
        if let Ok(mac) = id.parse::<Mac>() {
            let Some(place) = self.networks.get_mut(&key) else { return false };
            let Some(device) = place.devices.get_mut(&mac) else { return false };
            let first = known && !device.known;
            device.known = known;
            if let Some(name) = name {
                device.given = Words::new(name).some();
            }
            if first {
                place.changed(now, Changed::Named(mac));
            }
            return true;
        }
        let (inside, here, _) = self.both(network);
        let empty = Vec::new();
        let place = self.networks.get(&key);
        let doors = place.map_or(empty, |place| place.devices.iter().flat_map(|(mac, device)| device.lines(*mac, place)).collect());
        let exists = inside.iter().chain(&here).chain(&doors).any(|line| line.id.as_deref() == Some(id));
        let Some(place) = self.networks.get_mut(&key).filter(|_| exists) else { return false };
        if known { place.fine.insert(id.into()) } else { place.fine.remove(id) };
        true
    }

    /// What the router lets in, what waits for calls on this computer, and what of that needs a person.
    fn both(&self, network: &Network) -> (Vec<Line>, Vec<Line>, Vec<Todo>) {
        let place = network.id().and_then(|id| self.networks.get(&id));
        let judge = |line, id| judge(line, id, place);
        let mut todo = Vec::new();
        let mut needs = |line: &Line, make: &dyn Fn(&Line) -> Todo| {
            if let Some(id) = line.id.as_ref().filter(|_| line.level == Level::Look) {
                todo.push(Todo { id: id.clone(), ..make(line) });
            }
        };
        let router = network.router.map(|(ip, _)| ip.to_string()).unwrap_or_default();
        let inside = match place.and_then(|place| place.forwards.as_ref().map(|forwards| (place, forwards))) {
            None => Vec::new(),
            Some((_, None)) => vec![say::no_forwards(false)],
            Some((_, Some(list))) if list.is_empty() => vec![say::no_forwards(true)],
            Some((place, Some(list))) => list
                .iter()
                .map(|forward| {
                    let device = place.devices.iter().find(|(_, device)| device.ips.contains(&forward.to));
                    let name = if forward.to == network.ip { "this computer".into() } else { place.name(forward.to, network) };
                    let line = judge(say::forward(forward, &name), format!("forward {} {} {}:{}", if forward.tcp { "tcp" } else { "udp" }, forward.outside, forward.to, forward.inside));
                    needs(&line, &|_| Todo {
                        device: device.map(|(mac, _)| mac.to_string()),
                        kind: device.map(|(mac, device)| device.kind(*mac, network)).unwrap_or_default(),
                        ..say::forward_todo(forward, &name, &router)
                    });
                    line
                })
                .collect(),
        };
        let mut here: Vec<(bool, Line)> = Vec::new();
        for program in &self.here {
            let line = judge(say::program(program), format!("here {} {}", program.port, program.name));
            needs(&line, &|line| say::program_todo(line, program));
            // One line for a program with many ports, unless a person has to judge one of them.
            match here.iter_mut().find(|(_, other)| line.id.is_none() && other.id.is_none() && other.text == line.text) {
                Some((_, other)) => other.details = format!("{}, {}", other.details, line.details.replacen("Port ", "", 1)),
                None => here.push((!program.everyone, line)),
            }
        }
        here.sort_by_key(|(own, line)| (std::cmp::Reverse(line.level), *own));
        (inside, here.into_iter().map(|(_, line)| line).collect(), todo)
    }

    pub fn report(&self, network: Option<&Network>, looking: bool, hidden: Hidden, now: u64) -> Report {
        let Some(network) = network else {
            return Report { headline: say::NO_NETWORK.into(), looking, ..Report::default() };
        };
        let id = network.id();
        let empty = Place::default();
        let place = id.as_ref().and_then(|id| self.networks.get(id)).unwrap_or(&empty);
        let (inside, here, mut todo) = self.both(network);
        // From outside first, then the devices, then this computer, then who is new.
        let programs = todo.split_off(todo.iter().position(|todo| todo.what == What::Program).unwrap_or(todo.len()));
        let mut devices: Vec<Card> = Vec::new();
        let mut new = Vec::new();
        for (mac, device) in &place.devices {
            let card = device.card(*mac, network, place, now);
            let of = |todo: Todo| Todo { device: Some(card.id.clone()), kind: card.kind, ..todo };
            for (line, port) in card.lines.iter().filter(|line| line.level == Level::Look).filter_map(|line| Some((line, line.id.as_ref()?.rsplit(' ').next()?.parse().ok()?))) {
                todo.extend(say::door_todo(port, &quoted(&card.title)).map(|todo| of(Todo { id: line.id.clone().unwrap_or_default(), ..todo })));
            }
            if !card.known {
                new.push(of(Todo { id: card.id.clone(), ..say::new_todo(&card.title, now.saturating_sub(device.first)) }));
            }
            devices.push(card);
        }
        todo.extend(programs);
        if new.len() > MOST_NEW { todo.push(say::many_todo(new.len())) } else { todo.extend(new) }
        // What needs a look on top, then who is here, then who is away.
        let group = |card: &Card| if !card.known || card.lines.iter().any(|line| line.level == Level::Look) { 0 } else { 1 + u8::from(!card.present) };
        devices.sort_by_cached_key(|card| (group(card), !card.present, card.title.to_lowercase(), card.id.clone()));

        let behind = network.router.map(|(ip, mac)| match mac.and_then(network::maker) {
            Some(maker) => format!(", behind the router {ip} ({maker})"),
            None => format!(", behind the router {ip}"),
        });
        let allowed = place.allowed == Some(true) && !network.is_too_large();
        let page = (id.is_none() && !network.is_too_large()).then(|| hidden.page()).flatten();
        let ask = if id.is_some() { place.allowed.is_none() } else { hidden == Hidden::Ask };
        let question = (ask && !network.is_too_large()).then(|| say::question(network.size(), place.devices.len()));
        let looked = place.ended.map(|at| now.saturating_sub(at));
        let (level, headline, more) = if let Some(page) = &page {
            (Level::Look, page.title.clone(), page.text.clone())
        } else if question.is_some() {
            (Level::Look, say::WAITING.into(), String::new())
        } else if looking && looked.is_none() {
            (Level::Fine, say::LOOKING.into(), String::new())
        } else if !todo.is_empty() {
            (Level::Look, say::headline(todo.len()), say::more(todo.len(), devices.len(), looked))
        } else if network.is_too_large() {
            (Level::Fine, say::LISTENING.into(), say::TOO_LARGE.into())
        } else if !allowed {
            (Level::Fine, say::LISTENING.into(), say::LISTENING_MORE.into())
        } else {
            (Level::Fine, say::headline(0), say::more(0, devices.len(), looked))
        };
        let lately = place.changes.iter().rev().filter(|(at, _)| now.saturating_sub(*at) < DAY).map(|(at, changed)| Change { text: place.tell(*changed, network), when: say::ago(now.saturating_sub(*at)) }).collect();
        let quiet = if question.is_none() && page.is_none() && !allowed { say::ONLY_LISTENING } else { "" };
        let network = link::Network { id: id.unwrap_or_default(), name: format!("{}{}{quiet}", network.range(), behind.unwrap_or_default()), question, hidden: page, allowed };
        Report { number: 0, level, headline, more, todo, lately, network: Some(network), looking, devices, inside, here }
    }
}

impl Hidden {
    fn page(self) -> Option<Page> {
        match self {
            Hidden::Waiting | Hidden::Blocked => Some(say::hidden(cfg!(target_os = "macos"), say::SIGNED, self == Hidden::Waiting)),
            Hidden::Ask | Hidden::Refused => None,
        }
    }
}

/// So that nobody takes the name of a device for our own words.
fn quoted(name: &str) -> String {
    format!("“{name}”")
}

impl Place {
    fn changed(&mut self, at: u64, changed: Changed) {
        if self.changes.len() >= MOST_CHANGES {
            self.changes.remove(0);
        }
        self.changes.push((at, changed));
    }

    /// Whoever has this address, or the address itself.
    fn name(&self, ip: Ipv4Addr, network: &Network) -> String {
        self.devices.iter().find(|(_, device)| device.ips.contains(&ip)).map_or_else(|| ip.to_string(), |(mac, device)| quoted(&device.title(*mac, network)))
    }

    fn tell(&self, changed: Changed, network: &Network) -> String {
        let of = |mac: Mac| self.devices.get(&mac).map_or_else(|| mac.to_string(), |device| quoted(&device.title(mac, network)));
        match changed {
            Changed::New(mac) => say::changed_new(&of(mac)),
            Changed::Named(mac) => say::changed_name(&of(mac)),
            Changed::Closed(mac) => say::changed_door(&of(mac)),
            Changed::Shut(ip) => say::changed_forward(&self.name(ip, network)),
        }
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

    fn kind(&self, mac: Mac, network: &Network) -> Kind {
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
            (Kind::Other, None) => "Unknown device".into(),
            (kind, None) => say::kind_name(kind).into(),
            (kind, Some(maker)) => format!("{} by {maker}", say::kind_name(kind)),
        }
    }

    fn card(&self, mac: Mac, network: &Network, place: &Place, now: u64) -> Card {
        let (own, present) = (network.mac == Some(mac), self.last >= place.began);
        let own_kind = self.kind(mac, network);
        let kind = say::kind_name(own_kind);
        let about = match network::maker(mac) {
            _ if own => "The one that Watchling runs on".to_string(),
            Some(maker) => format!("{kind}, made by {maker}"),
            None if mac.is_made_up() => format!("{}. {}", if own_kind == Kind::Phone { say::PHONE } else { kind }, say::MADE_UP),
            None => format!("{kind}, maker unknown"),
        };
        let ips: Vec<_> = self.ips.iter().map(Ipv4Addr::to_string).collect();
        let seen = if present { "here now".to_string() } else { format!("last seen {}", say::ago(now.saturating_sub(self.last))) };
        Card {
            id: mac.to_string(),
            kind: if own { Kind::Computer } else { own_kind },
            title: self.title(mac, network),
            about,
            seen: format!("First seen {}, {seen}", say::ago(now.saturating_sub(self.first))),
            details: format!("{} · {mac}", if ips.is_empty() { "no address".into() } else { ips.join(", ") }),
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
        assert_eq!(report.headline, "5 things to look at");
        let camera = &report.devices[0];
        assert_eq!((camera.title.as_str(), camera.about.as_str(), camera.known, camera.present), ("Hall", "Camera, made by Apple, Inc.", false, true));
        assert_eq!(camera.lines[0].level, Level::Look, "the video before the page");
        assert_eq!(camera.details, "192.168.1.7 · 50:a6:d8:00:00:07");
        assert_eq!(camera.seen, "First seen 1 minute ago, here now");
        assert!(report.inside[0].text.contains("“Hall”"));
        let todo: Vec<_> = report.todo.iter().map(|todo| (todo.what, todo.title.as_str(), todo.kind)).collect();
        assert_eq!(todo, [
            (What::Forward, "The whole Internet can reach “Hall”", Kind::Camera),
            (What::Door, "“Hall” offers its video to your network", Kind::Camera),
            (What::Program, "postgres on this computer answers to everyone", Kind::Computer),
            (What::New, "New in your network: Router by Apple, Inc.", Kind::Router),
            (What::New, "New in your network: Hall", Kind::Camera),
        ]);
        assert_eq!((report.todo[1].id.as_str(), report.todo[1].device.as_deref()), ("door 50:a6:d8:00:00:07 554", Some(camera.id.as_str())));
        assert!(report.here[0].text.starts_with("postgres: a database"));

        for id in [camera.id.clone(), ROUTER.to_string()] {
            assert!(list.know(&home, &id, true, None, 160), "{id}");
        }
        // Whoever knows the camera hasn't said yet that its open door is fine.
        assert_eq!(list.report(Some(&home), false, Hidden::Ask, 160).headline, "3 things to look at");
        for id in [camera.lines[0].id.clone().unwrap(), report.inside[0].id.clone().unwrap(), report.here[0].id.clone().unwrap()] {
            assert!(list.know(&home, &id, true, None, 160), "{id}");
        }
        assert_eq!(list.report(Some(&home), false, Hidden::Ask, 160).headline, "All fine");
        assert!(!list.know(&home, "02:00:00:00:00:99", true, None, 160) && !list.know(&home, "here 1 x", true, None, 160));
        let named = list.report(Some(&home), false, Hidden::Ask, 160).lately;
        assert_eq!(named.iter().map(|change| change.text.as_str()).collect::<Vec<_>>(), ["You know Router by Apple, Inc.", "You know “Hall”"].map(|text| text.replace("Router by Apple, Inc.", "“Router by Apple, Inc.”")));
        // Taken back.
        assert!(list.know(&home, &camera.id, false, Some("  My\ncamera "), 160));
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
        for (hidden, asks) in [(Hidden::Ask, true), (Hidden::Waiting, false), (Hidden::Blocked, false), (Hidden::Refused, false)] {
            let its = list.report(Some(&unknown), false, hidden, 160).network.unwrap();
            assert_eq!((its.question.is_some(), its.allowed, its.id.as_str()), (asks, false, ""));
            assert_eq!(its.hidden.is_some(), matches!(hidden, Hidden::Waiting | Hidden::Blocked), "never a dead end");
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
        assert!(!of(CAMERA).present && of(CAMERA).details.starts_with("no address") && of(CAMERA).seen.ends_with("last seen 2 days ago"));
        assert_eq!(of(phone).title, "Phone or tablet");
        assert_eq!(report.devices[0].id, phone.to_string(), "new and here comes first");
    }

    #[test]
    fn tells_what_got_better_and_only_that() {
        let (mut list, home, id) = filled();
        let changes = |list: &List, at| list.report(Some(&home), false, Hidden::Ask, at).lately.into_iter().map(|change| change.text).collect::<Vec<_>>();
        assert!(changes(&list, 200).is_empty(), "the first evening is no news");
        list.add(&id, at(200, Fact::Doors { mac: CAMERA, open: Vec::new() }));
        assert!(changes(&list, 200).is_empty(), "a camera that sleeps has closed nothing");
        list.add(&id, at(300, Fact::Doors { mac: CAMERA, open: vec![Door { port: 80, says: None }, Door { port: 554, says: None }] }));
        list.add(&id, at(400, Fact::Doors { mac: CAMERA, open: vec![Door { port: 80, says: None }] }));
        list.add(&id, at(400, Fact::Forwards { list: None }));
        list.add(&id, at(400, Fact::Forwards { list: Some(vec![Forward { outside: 8554, to: ip(7), inside: 554, tcp: true, asked_by: Words::new("cam") }]) }));
        list.add(&id, at(500, Fact::Forwards { list: Some(Vec::new()) }));
        for n in 20..24 {
            list.add(&id, at(600, Fact::Device { mac: Mac([0x52, 0, 0, 0, 0, n]), ip: ip(n) }));
        }
        assert_eq!(changes(&list, 600)[4..], ["Your router has closed the door to “Hall”", "“Hall” has closed a door that worried"]);
        let report = list.report(Some(&home), false, Hidden::Ask, 600);
        assert_eq!((report.todo.last().unwrap().what, report.todo.iter().filter(|todo| todo.what == What::New).count()), (What::Many, 0), "many new ones get one line together");
        assert!(changes(&list, 600 + DAY).is_empty());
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
        list.know(&home, &CAMERA.to_string(), true, Some("Hall camera"), 160);
        list.save(&folder).unwrap();
        let again = List::load(&folder).report(Some(&home), false, Hidden::Ask, 160);
        assert_eq!(again.devices.iter().find(|card| card.known && card.id == CAMERA.to_string()).unwrap().title, "Hall camera");
        fs::write(folder.join("list.json"), "{\"format\":1,\"netw").unwrap();
        assert!(List::load(&folder).networks.is_empty());
        assert!(folder.join("list.unreadable.json").exists(), "kept, so that nothing is lost");
        fs::remove_dir_all(folder).unwrap();
    }
}
