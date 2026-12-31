//! How the service talks to the app and to the command line: over a connection that only exists inside this machine.
//! One question and one answer per line, as JSON.
//!
//! The service writes the sentences, so that the app, the command line and later the console say the same.

use interprocess::local_socket::{Listener, ListenerOptions, Name, Stream, prelude::*};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use std::{env, fs, thread};

/// Goes up when an older app or service would misunderstand a message.
pub const FORMAT: u32 = 2;

const LONGEST_QUESTION: u64 = 64 << 10;
/// 5,000 devices with all their doors are about 5 MB.
const LONGEST_ANSWER: u64 = 64 << 20;
const MOST_CALLERS: usize = 32;

#[derive(Debug, Serialize, Deserialize)]
struct Question {
    format: u32,
    ask: Ask,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ask {
    /// What there is to show. `Same` if nothing changed since that number.
    Report { since: Option<u64> },
    /// Whether we may knock at the devices of this network.
    Allow { network: String, yes: bool },
    /// Look around now.
    Look,
    /// "I know this device", with a name if there is one. Or "This is fine", for a line.
    Know { id: String, name: Option<String> },
    /// "I don't know this one after all."
    Forget { id: String },
    /// End the service.
    Stop,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Report(Box<Report>),
    Same,
    Done,
    /// Why not, in words for a person.
    No(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    #[default]
    Fine,
    Look,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub number: u64,
    pub level: Level,
    /// The one line on top.
    pub headline: String,
    /// The line below it, such as when we looked around last.
    pub more: String,
    /// What needs a person, the worst first.
    pub todo: Vec<Todo>,
    /// What changed in the last 24 hours, the latest first.
    pub lately: Vec<Change>,
    pub network: Option<Network>,
    /// We are looking around right now.
    pub looking: bool,
    pub devices: Vec<Card>,
    /// What the router lets in from outside.
    pub inside: Vec<Line>,
    /// What waits for calls on this computer.
    pub here: Vec<Line>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Network {
    pub id: String,
    /// "192.168.1.0/24, behind the router 192.168.1.1 (Maker)"
    pub name: String,
    /// The question before the first knock. Gone once it is answered.
    pub question: Option<Page>,
    /// A person said yes, but the system still hides the network. What to do about it.
    pub hidden: Option<Page>,
    /// What we may do here.
    pub allowed: bool,
}

/// What fills the whole window, as nothing else can go on before it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub title: String,
    pub text: String,
    pub points: Vec<String>,
    /// What we promise not to do.
    pub never: Vec<String>,
    pub note: String,
    /// The settings of the system help here.
    pub settings: bool,
    /// Something is going on. There is nothing to press for the moment.
    pub waiting: bool,
    /// Trying again can help.
    pub again: bool,
}

/// What a device is, as far as we can guess.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Router,
    Computer,
    Phone,
    Tv,
    Camera,
    Home,
    Printer,
    #[default]
    Other,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// A device that nobody knows yet.
    #[default]
    New,
    /// Too many of those for one line each.
    Many,
    /// An open door of a device.
    Door,
    /// A program on this computer.
    Program,
    /// The router lets somebody in.
    Forward,
}

/// Something that a person should look at, and what they can do about it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Todo {
    pub what: What,
    /// For [`Ask::Know`].
    pub id: String,
    /// The [`Card`] that it is about.
    pub device: Option<String>,
    pub kind: Kind,
    pub title: String,
    pub text: String,
    /// "Turn off its old, unsafe door"
    pub advice: String,
    pub steps: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub text: String,
    /// "2 hours ago"
    pub when: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub id: String,
    pub kind: Kind,
    pub title: String,
    /// "Camera, by Maker"
    pub about: String,
    /// "First seen 12 days ago, here now"
    pub seen: String,
    /// Addresses, for people who want to know exactly.
    pub details: String,
    pub known: bool,
    /// The computer that Watchling runs on.
    pub own: bool,
    /// It answered the last time we looked.
    pub present: bool,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Line {
    /// For [`Ask::Know`], if a person can say that this is fine.
    pub id: Option<String>,
    pub level: Level,
    pub text: String,
    /// For people who want to know exactly.
    pub details: String,
}

/// Where Watchling keeps its things. Only its owner may look inside, and that also guards the connection.
pub fn home() -> io::Result<PathBuf> {
    let from = |name: &str| env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from).filter(|path| path.is_absolute());
    let home = from("WATCHLING_HOME")
        .or_else(|| match env::consts::OS {
            "windows" => from("LOCALAPPDATA").map(|dir| dir.join("Watchling")),
            "macos" => from("HOME").map(|dir| dir.join("Library/Application Support/Watchling")),
            _ => from("XDG_STATE_HOME").or_else(|| from("HOME").map(|dir| dir.join(".local/state"))).map(|dir| dir.join("watchling")),
        })
        .ok_or_else(|| io::Error::other("this account has no home folder"))?;
    fs::create_dir_all(&home)?;
    #[cfg(unix)]
    fs::set_permissions(&home, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(home)
}

#[cfg(unix)]
fn name(home: &Path) -> io::Result<Name<'static>> {
    home.join("link").to_fs_name::<interprocess::local_socket::GenericFilePath>()
}

/// Pipes have no folder on Windows. So the folder's own path is in the name, as every account has another one.
#[cfg(windows)]
fn name(home: &Path) -> io::Result<Name<'static>> {
    let text: String = home.to_string_lossy().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    format!("watchling-{text}").to_ns_name::<interprocess::local_socket::GenericNamespaced>()
}

pub struct Server(Listener);

impl Server {
    /// Fails if another service already answers there.
    pub fn new(home: &Path) -> io::Result<Server> {
        if Stream::connect(name(home)?).is_ok() {
            return Err(io::Error::new(io::ErrorKind::AddrInUse, "Watchling is already running"));
        }
        // What a service left behind that ended without cleaning up.
        #[cfg(unix)]
        let _ = fs::remove_file(home.join("link"));
        let options = ListenerOptions::new().name(name(home)?);
        #[cfg(windows)]
        let options = {
            use interprocess::os::windows::{local_socket::ListenerOptionsExt, security_descriptor::SecurityDescriptor};
            // Only whoever started the service, and the system. Without this, every account could listen.
            options.security_descriptor(SecurityDescriptor::deserialize(widestring::u16cstr!("D:P(A;;GA;;;OW)(A;;GA;;;SY)"))?)
        };
        Ok(Server(options.create_sync()?))
    }

    /// Answers until the program ends.
    pub fn run(self, answer: impl Fn(Ask) -> Answer + Send + Sync + 'static) {
        let (answer, callers) = (Arc::new(answer), Arc::new(AtomicUsize::new(0)));
        for stream in self.0.incoming() {
            let Ok(stream) = stream else {
                thread::sleep(Duration::from_millis(50));
                continue;
            };
            if callers.fetch_add(1, Ordering::SeqCst) >= MOST_CALLERS {
                callers.fetch_sub(1, Ordering::SeqCst);
                continue;
            }
            let (answer, its) = (answer.clone(), callers.clone());
            let started = thread::Builder::new().name("link".into()).spawn(move || {
                let _ = serve(stream, &*answer);
                its.fetch_sub(1, Ordering::SeqCst);
            });
            if started.is_err() {
                callers.fetch_sub(1, Ordering::SeqCst);
            }
        }
    }
}

fn serve(stream: Stream, answer: &dyn Fn(Ask) -> Answer) -> io::Result<()> {
    // Windows has no such limit for pipes. There, `MOST_CALLERS` alone has to do.
    let _ = stream.set_recv_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_send_timeout(Some(Duration::from_secs(10)));
    let mut reader = BufReader::new(stream);
    let line = line(&mut reader, LONGEST_QUESTION)?;
    let said = match serde_json::from_slice::<Question>(&line) {
        Ok(question) if question.format == FORMAT => answer(question.ask),
        _ => Answer::No("This version of the app doesn't fit to the service. Please update both.".into()),
    };
    write(reader.get_mut(), &said)
}

fn line(reader: &mut impl BufRead, longest: u64) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    reader.take(longest).read_until(b'\n', &mut line)?;
    if line.last() == Some(&b'\n') { Ok(line) } else { Err(io::Error::new(io::ErrorKind::InvalidData, "half a message")) }
}

fn write(stream: &mut impl Write, message: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    stream.write_all(&line)?;
    stream.flush()
}

/// Asks the service. An error means that nobody is watching.
pub fn ask(home: &Path, ask: Ask) -> io::Result<Answer> {
    ask_in(home, FORMAT, ask)
}

/// Ends the service, also one of an older version. True once nobody answers any more, so that a new one can start.
pub fn stop(home: &Path) -> bool {
    for format in (1..=FORMAT).rev() {
        match ask_in(home, format, Ask::Stop) {
            Ok(Answer::Done) => break,
            Ok(_) => {}
            Err(_) => return true,
        }
    }
    for _ in 0..50 {
        if name(home).and_then(Stream::connect).is_err() {
            return true;
        }
        thread::sleep(Duration::from_millis(100));
    }
    false
}

fn ask_in(home: &Path, format: u32, ask: Ask) -> io::Result<Answer> {
    let stream = Stream::connect(name(home)?)?;
    let _ = stream.set_recv_timeout(Some(Duration::from_secs(10)));
    let mut reader = BufReader::new(stream);
    write(reader.get_mut(), &Question { format, ask })?;
    Ok(serde_json::from_slice(&line(&mut reader, LONGEST_ANSWER)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn folder(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("wl-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn question_and_answer() {
        let home = folder("qa");
        assert!(ask(&home, Ask::Look).is_err(), "nobody is there yet");
        let server = Server::new(&home).unwrap();
        thread::spawn(|| server.run(|ask| if ask == Ask::Look { Answer::Done } else { Answer::No("no".into()) }));
        assert_eq!(ask(&home, Ask::Look).unwrap(), Answer::Done);
        assert_eq!(ask(&home, Ask::Report { since: None }).unwrap(), Answer::No("no".into()));
        assert!(Server::new(&home).is_err(), "one service is enough");

        // Garbage, half a message, another format, and a flood: each gets no or nothing, and the service goes on.
        for bytes in [&b"garbage\n"[..], b"", b"{\"format\":2", b"{\"format\":99,\"ask\":\"look\"}\n", &vec![b'x'; 200_000]] {
            let mut stream = Stream::connect(name(&home).unwrap()).unwrap();
            let _ = stream.write_all(bytes);
            drop(stream);
        }
        assert_eq!(ask(&home, Ask::Look).unwrap(), Answer::Done);
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn many_who_say_nothing_dont_stop_the_service_for_long() {
        let home = folder("many");
        let server = Server::new(&home).unwrap();
        thread::spawn(|| server.run(|_| Answer::Done));
        let silent: Vec<_> = (0..MOST_CALLERS + 5).map(|_| Stream::connect(name(&home).unwrap()).unwrap()).collect();
        drop(silent);
        let start = Instant::now();
        while ask(&home, Ask::Look).is_err() {
            assert!(start.elapsed() < Duration::from_secs(5));
        }
        fs::remove_dir_all(home).unwrap();
    }
}
