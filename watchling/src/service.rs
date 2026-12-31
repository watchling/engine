//! The part that runs in the background: looks around now and then, and answers the app and the command line.

use crate::list::{Hidden, List};
use crate::say;
use event::{Event, Fact};
use link::{Answer, Ask, Report, Server};
use network::Network;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{io, thread};

/// How often we see which network we are in, and who is next to us, without sending anything.
const GLANCE: Duration = Duration::from_secs(20);
/// How often we look around, and how often we knock at the doors of a device that we have already seen.
const LOOK: u64 = 5 * 60;
const DOORS: u64 = 60 * 60;
/// How long a yes counts while the system still hides which network this is. Not for long, as the computer may move.
const YES: u64 = 10 * 60;
/// How long the system may take for its own question, before we show where its setting is.
const ITS_QUESTION: u64 = 20;

struct State {
    list: List,
    network: Option<Network>,
    looking: bool,
    hidden: Hidden,
    /// For which addresses a person said yes, and when, before we knew which network it is.
    yes: Option<(String, u64)>,
    /// A person wants us to look now.
    asked: bool,
    last: Option<Report>,
    number: u64,
}

struct Service {
    home: PathBuf,
    machine: String,
    state: Mutex<State>,
    wake: Condvar,
}

pub fn run(home: &Path) -> io::Result<()> {
    let server = Server::new(home)?;
    let state = State { list: List::load(home), network: None, looking: false, hidden: Hidden::Ask, yes: None, asked: false, last: None, number: 0 };
    let service = Arc::new(Service { home: home.into(), machine: "this".into(), state: Mutex::new(state), wake: Condvar::new() });
    let watcher = service.clone();
    thread::Builder::new().name("watch".into()).spawn(move || watcher.watch())?;
    server.run(move |ask| service.answer(ask));
    Ok(())
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_secs()).unwrap_or(0)
}

impl Service {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn event(&self, fact: Fact) -> Event {
        Event { format: event::FORMAT, at: now(), machine: self.machine.clone(), fact }
    }

    fn watch(&self) {
        loop {
            let network = Network::current();
            let programs = network::programs();
            let id = network.as_ref().and_then(Network::id);
            {
                let mut state = self.state();
                state.network = network.clone();
                let key = id.clone().unwrap_or_default();
                if let Some(programs) = programs {
                    state.list.add(&key, self.event(Fact::Here { programs }));
                }
            }
            let waiting = network.as_ref().is_some_and(|network| self.unknown(network, id.as_deref()));
            if let (Some(network), Some(id)) = (network, id) {
                self.network(&network, &id);
            }
            let state = self.state();
            if !state.asked {
                drop(self.wake.wait_timeout(state, if waiting { Duration::from_secs(2) } else { GLANCE }));
            }
        }
    }

    /// A person said yes, but the system still hides which network this is. True as long as that can change.
    fn unknown(&self, network: &Network, id: Option<&str>) -> bool {
        let mut state = self.state();
        let Some((range, since)) = state.yes.clone() else { return false };
        // By the clock on the wall, which also goes on while the computer sleeps.
        let since = now().saturating_sub(since);
        if range != network.range() || since > YES {
            state.yes = None;
            state.hidden = if range == network.range() && id.is_none() { Hidden::Blocked } else { Hidden::Ask };
            return false;
        }
        if let Some(id) = id {
            state.list.allow(id, true);
            state.yes = None;
            state.hidden = Hidden::Ask;
            state.asked = true;
            return false;
        }
        if since > ITS_QUESTION {
            state.hidden = Hidden::Blocked;
        }
        drop(state);
        network::greet(network);
        true
    }

    fn network(&self, network: &Network, id: &str) {
        let doors = {
            let mut state = self.state();
            let asked = std::mem::take(&mut state.asked);
            let due = state.list.looked_at(id).is_none_or(|at| now().saturating_sub(at) >= LOOK);
            if state.list.allowed(id) == Some(true) && !network.is_too_large() && (asked || due) {
                state.looking = true;
                state.list.begin(id, now());
                Some((asked, state.list.doors_at(id)))
            } else {
                None
            }
        };
        let Some((asked, doors)) = doors else {
            // Only what this computer knows by itself.
            let found = network::neighbours(network);
            let mut state = self.state();
            for (ip, mac) in found {
                state.list.add(id, self.event(Fact::Device { mac, ip }));
            }
            return;
        };
        let (stop, done) = (AtomicBool::new(false), AtomicBool::new(false));
        thread::scope(|scope| {
            // Somebody may close the laptop and open it in a café. Or say no after all.
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    let same = Network::current().and_then(|now| now.id()).as_deref() == Some(id);
                    if !same || self.state().list.allowed(id) != Some(true) {
                        stop.store(true, Ordering::Relaxed);
                    }
                    for _ in 0..10 {
                        if !done.load(Ordering::Relaxed) {
                            thread::sleep(Duration::from_millis(100));
                        }
                    }
                }
            });
            let due = |mac| asked || doors.get(&mac).is_none_or(|at| now().saturating_sub(*at) >= DOORS);
            network::look(network, &stop, &due, &|fact| self.state().list.add(id, self.event(fact)));
            done.store(true, Ordering::Relaxed);
        });
        let mut state = self.state();
        state.looking = false;
        if !stop.load(Ordering::Relaxed) {
            state.list.end(id, now());
        }
        self.save(&state);
    }

    fn save(&self, state: &State) {
        if let Err(e) = state.list.save(&self.home) {
            crate::complain(&format!("Can't write to {}: {e}", self.home.display()));
        }
    }

    fn answer(&self, ask: Ask) -> Answer {
        let mut state = self.state();
        match ask {
            Ask::Report { since } => {
                let report = state.list.report(state.network.as_ref(), state.looking, state.hidden, now());
                if state.last.as_ref() != Some(&report) {
                    state.number += 1;
                    state.last = Some(report.clone());
                }
                if since == Some(state.number) { Answer::Same } else { Answer::Report(Box::new(Report { number: state.number, ..report })) }
            }
            Ask::Allow { network, yes } => {
                let Some(current) = state.network.clone() else { return Answer::No(say::NO_NETWORK.into()) };
                if current.id().unwrap_or_default() != network {
                    return Answer::No(say::NOT_THIS_NETWORK.into());
                }
                if current.is_too_large() {
                    return Answer::No(say::TOO_LARGE.into());
                }
                if network.is_empty() {
                    state.hidden = if yes { Hidden::Waiting } else { Hidden::Refused };
                    state.yes = yes.then(|| (current.range(), now()));
                    self.wake.notify_all();
                    return Answer::Done;
                }
                state.list.allow(&network, yes);
                state.asked = yes;
                self.save(&state);
                self.wake.notify_all();
                Answer::Done
            }
            Ask::Look => {
                let network = state.network.as_ref();
                if network.is_some_and(Network::is_too_large) {
                    return Answer::No(say::TOO_LARGE.into());
                }
                if network.and_then(Network::id).and_then(|id| state.list.allowed(&id)) != Some(true) {
                    return Answer::No(say::NOT_ALLOWED.into());
                }
                // Impatient clicks don't make us knock again right after.
                state.asked = !state.looking;
                self.wake.notify_all();
                Answer::Done
            }
            Ask::Know { id, name } => self.know(&mut state, &id, true, name.as_deref()),
            Ask::Forget { id } => self.know(&mut state, &id, false, None),
            Ask::Stop => {
                self.save(&state);
                // A moment later, so that whoever asked still gets the answer.
                thread::spawn(|| {
                    thread::sleep(Duration::from_millis(300));
                    std::process::exit(0);
                });
                Answer::Done
            }
        }
    }

    fn know(&self, state: &mut State, id: &str, known: bool, name: Option<&str>) -> Answer {
        let Some(network) = state.network.clone() else { return Answer::No(say::NO_NETWORK.into()) };
        if !state.list.know(&network, id, known, name, now()) {
            return Answer::No(say::UNKNOWN.into());
        }
        self.save(state);
        Answer::Done
    }
}
