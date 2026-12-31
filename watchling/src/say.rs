//! Every sentence that a user reads, in one place, so that somebody can translate it.
//! For people who have never opened a terminal. Technical words go into the details.

use event::{Forward, Program};
use link::{Kind, Level, Line, Page, Todo, What};

pub const NO_NETWORK: &str = "This computer isn't connected to a home or office network";
pub const LOOKING: &str = "Looking around your network…";
pub const WAITING: &str = "Watchling needs your answer before it looks around";
pub const LISTENING: &str = "Only listening";
pub const LISTENING_MORE: &str = "You said no here, so Watchling doesn't knock at the devices of this network.";
pub const ONLY_LISTENING: &str = ". Only listening";
pub const FINE: &str = "All fine";
pub const TOO_LARGE: &str = "This network is too large to knock at every address, so Watchling only listens";
pub const NOT_THIS_NETWORK: &str = "This computer is now on another network. Please look again.";
pub const NOT_ALLOWED: &str = "You haven't allowed that for this network yet";
pub const UNKNOWN: &str = "This device or door isn't on the list any more";

/// The question before the first knock. In the app, it fills the window.
pub fn question(addresses: u32, seen: usize) -> Page {
    let met = match seen {
        0 => String::new(),
        1 => " This computer has already met one device in it.".into(),
        n => format!(" This computer has already met {n} devices in it."),
    };
    Page {
        title: "May I look around in your network?".into(),
        text: format!("Then I can tell you which devices are in it, and which of their doors are open.{met}"),
        points: vec![
            format!("I knock at up to {addresses} addresses, one door after the other. That takes about half a minute."),
            "Everything stays here. Nothing is sent to the Internet, and you need no account.".into(),
        ],
        never: vec!["I never try a password, and never change anything on a device.".into()],
        note: "Only say yes at home, or where you are responsible for the network. Say no in a café, at work, and where machines, medical devices or building controls are connected. You can change your answer at any time.".into(),
        settings: false,
        waiting: false,
        again: false,
    }
}

/// Whether this program got a signature from Apple. `scripts/make_mac_app.sh` signs it, and says so.
pub const SIGNED: bool = option_env!("WATCHLING_SIGN").is_some();

/// After a yes, as long as the system hides the network. A Mac has a permission of its own for that, and it only counts for
/// programs with a signature.
pub fn hidden(mac: bool, signed: bool, just_now: bool) -> Page {
    let helpless = mac && !signed;
    let (title, text, points, note): (_, _, &[&str], _) = match (mac, just_now) {
        _ if helpless => (
            "This version can't see your devices on a Mac",
            "macOS shows the devices on a network only to apps with a signature from Apple. This test version has none, and no switch in the settings changes that.",
            &[],
            "I still check this computer: which of its programs answer to others on this network.",
        ),
        (true, true) => (
            "Now your Mac wants to hear it, too",
            "You said yes to me. Your Mac asks you once more, in its own window.",
            &["Wait for the question whether Watchling may find devices on your local network.", "Choose Allow.", "Come back here. I go on by myself."],
            "No question? That is fine, too. In a moment, I'll show you where the switch is.",
        ),
        (true, false) => (
            "Your Mac still hides the network from me",
            "You said yes, and now your Mac wants to hear it, too. Until then I can't see any device.",
            &["Open the settings with the button below, and choose Local Network under Privacy & Security.", "Turn on the switch next to Watchling. It isn't in the list? Press + and choose Watchling.", "Come back here. I go on by myself."],
            "Older Macs have no + there. Then press Try again, and your Mac should ask you itself.",
        ),
        (false, true) => ("One moment", "I'm finding out which network this is.", &[], ""),
        (false, false) => ("I can't tell which network this is", "Your system doesn't tell me the hardware address of your router. Without it, I might mistake a café for your home.", &["Check that this computer is connected to your router.", "Press Try again."], ""),
    };
    Page { title: title.into(), text: text.into(), points: points.iter().map(|point| (*point).into()).collect(), never: Vec::new(), note: note.into(), settings: mac && signed && !just_now, waiting: just_now && !helpless, again: !helpless }
}

pub fn headline(things: usize) -> String {
    match things {
        0 => FINE.into(),
        1 => "One thing to look at".into(),
        n => format!("{n} things to look at"),
    }
}

/// The line below the headline.
pub fn more(things: usize, devices: usize, looked: Option<u64>) -> String {
    let rest = match (things, devices) {
        (0, 0) => String::new(),
        (0, 1) => "One device, and you know it. ".into(),
        (0, n) => format!("{n} devices, and you know all of them. "),
        _ => "Nothing else stands out. ".into(),
    };
    format!("{rest}{}", looked.map(|seconds| format!("Last look: {}.", ago(seconds))).unwrap_or_default()).trim_end().into()
}

/// What it is, from what it offers and which doors are open. A guess, and never more than that.
pub fn kind(offers: &str, doors: &[u16], router: bool, made_up: bool) -> Kind {
    let offers = offers.to_ascii_lowercase();
    let any = |words: &[&str]| words.iter().any(|word| offers.contains(word));
    let open = |ports: &[u16]| ports.iter().any(|port| doors.contains(port));
    if router || any(&["internetgatewaydevice"]) {
        Kind::Router
    } else if any(&["_ipp", "_printer", "_pdl-datastream", "_scanner", ":printer:"]) || open(&[9100, 515]) {
        Kind::Printer
    } else if any(&["_axis-video", "_rtsp", "_onvif", "digitalsecuritycamera"]) || open(&[554, 37777]) {
        Kind::Camera
    } else if any(&["_hap.", "_homekit", "_matter", "_hue", "_shelly", "_esphomelib", "_home-assistant", "_miio", ":light", ":binarylight"]) || open(&[8123, 1883]) {
        Kind::Home
    } else if any(&["_googlecast", "_androidtvremote", "mediarenderer", "_roku", "_amzn-wplay", "_sonos", "_spotify-connect"]) {
        Kind::Tv
    } else if any(&["_smb", "_afpovertcp", "_adisk", "_nfs", "_workstation", "_rfb", "_ssh", "mediaserver"]) || open(&[445, 548, 3389, 139, 2049]) {
        Kind::Computer
    } else if any(&["_companion-link", "_airplay", "_raop"]) {
        // Something by Apple. That can be a computer, too, even with a made-up address.
        Kind::Other
    } else if made_up || any(&["_apple-mobdev2"]) {
        Kind::Phone
    } else {
        Kind::Other
    }
}

pub fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Router => "Router",
        Kind::Computer => "Computer or storage",
        Kind::Phone => "Phone or tablet",
        Kind::Tv => "TV or speaker",
        Kind::Camera => "Camera",
        Kind::Home => "Smart home device",
        Kind::Printer => "Printer",
        Kind::Other => "Device",
    }
}

pub const PHONE: &str = "Most likely a phone or tablet";
pub const MADE_UP: &str = "It uses a made-up hardware address, as phones do, so its maker is unknown";

/// What an open door means. `None` for a port that we don't know.
fn door(port: u16) -> Option<(Level, &'static str, &'static str)> {
    use Level::{Fine, Look};
    Some(match port {
        21 => (Look, "FTP", "Files can be fetched from it, and the password travels unprotected"),
        22 => (Fine, "SSH", "Somebody with a password or a key can control it from another computer"),
        23 | 2323 => (Look, "Telnet", "It can be controlled over the network without any encryption. Turn Telnet off in its settings, if you can"),
        80 | 3000 | 5000 | 8000 | 8080 => (Fine, "web page", "Anyone on this network can open its web page"),
        443 | 8443 => (Fine, "web page, encrypted", "Anyone on this network can open its web page"),
        139 | 445 | 548 | 2049 => (Fine, "file sharing", "It shares files on this network"),
        515 | 631 | 9100 => (Fine, "printing", "Anyone on this network can print on it"),
        554 | 37777 => (Look, "video", "Its video can be requested over the network. Make sure that it asks for a password of your own"),
        1433 | 3306 | 5432 | 6379 | 9200 | 11211 | 27017 => (Look, "database", "A database answers to everyone on this network"),
        1883 | 8883 => (Fine, "MQTT", "It passes on messages of smart home devices"),
        2375 => (Look, "Docker", "Anyone on this network can take it over completely, through Docker. Close this door"),
        3389 | 5900 => (Fine, "remote desktop", "Somebody with a password can see and control its screen from another computer"),
        5555 => (Look, "Android debugging", "It is open for app developers, and anyone on this network may be able to control it. Turn debugging off"),
        8123 => (Fine, "Home Assistant", "Anyone on this network can open its page"),
        _ => return None,
    })
}

pub fn open_door(port: u16, says: Option<&str>) -> Line {
    let (level, name, text) = door(port).unwrap_or((Level::Fine, "unknown", "Something answers there"));
    let says = says.map(|says| format!(", it says: {says}")).unwrap_or_default();
    Line { id: None, level, text: text.into(), details: format!("Port {port} ({name}){says}") }
}

/// A program that waits for calls, and why that is worth a look, if it is.
pub fn program(program: &Program) -> Line {
    let name = Some(program.name.as_str()).filter(|name| !name.is_empty()).unwrap_or("A program");
    let known = door(program.port);
    let what = known.map(|(_, what, _)| format!(" ({what})")).unwrap_or_default();
    let (level, text) = match (program.everyone, known) {
        (false, _) => (Level::Fine, format!("{name} only answers to this computer")),
        (true, Some((Level::Look, "database", _))) => (Level::Look, format!("{name}: a database on this computer answers to everyone on this network. Let it listen to 127.0.0.1 only")),
        (true, Some((Level::Look, _, _))) => (Level::Look, format!("{name} answers to everyone on this network, and that is risky for this kind of program")),
        (true, _) => (Level::Fine, format!("{name} answers to everyone on this network")),
    };
    Line { id: None, level, text, details: format!("Port {}{what}", program.port) }
}

pub fn forward(forward: &Forward, device: &str) -> Line {
    let kind = if forward.tcp { "TCP" } else { "UDP" };
    let by = Some(forward.asked_by.as_str()).filter(|by| !by.is_empty()).map(|by| format!(", asked for by: {by}")).unwrap_or_default();
    Line {
        id: None,
        level: Level::Look,
        text: format!("The whole Internet can reach {device}. Is that what you want?"),
        details: format!("{kind} port {} of your router leads to {}:{}{by}", forward.outside, forward.to, forward.inside),
    }
}

const AGAIN: &str = "Come back and press Check again.";

/// What a person can do about an open door. `None` if it is no reason to worry.
pub fn door_todo(port: u16, name: &str) -> Option<Todo> {
    let (_, _, text) = door(port).filter(|(level, ..)| *level == Level::Look)?;
    let its = "Open the page of the device, or its app.";
    let (title, advice, first, then) = match port {
        21 => (format!("{name} has an old, unsafe door open"), "Turn off its old, unsafe door", its, "Look for FTP under Network, Sharing or Services, and turn it off."),
        23 | 2323 => (format!("{name} has an old, unsafe door open"), "Turn off its old, unsafe door", its, "Look for Telnet under Network or Advanced, and turn it off."),
        554 | 37777 => (format!("{name} offers its video to your network"), "Make sure that only you can watch", its, "Look for RTSP or ONVIF. Turn it off if you don't need it. If you do, give it a password of your own."),
        2375 => (format!("Anyone in your network can take over {name}"), "Close this door today", "Open the settings of Docker on that device.", "Turn off the access over the network (TCP), or protect it with TLS."),
        5555 => (format!("{name} is open for app developers"), "Turn debugging off", "Open the settings on the device itself.", "Look for Developer options, and turn debugging off."),
        _ => (format!("A database on {name} answers to everyone"), "Close it to the network", "Open the settings of the database on that device.", "Let it listen to 127.0.0.1 only, or give it a password."),
    };
    let steps = vec![first.into(), then.into(), format!("{AGAIN} If there is no such setting, an update of the device may bring it.")];
    Some(Todo { what: What::Door, title, text: format!("{}.", text.trim_end_matches('.')), advice: advice.into(), steps, ..Todo::default() })
}

pub fn program_todo(line: &Line, program: &Program) -> Todo {
    let name = Some(program.name.as_str()).filter(|name| !name.is_empty()).unwrap_or("A program");
    Todo {
        what: What::Program,
        kind: Kind::Computer,
        title: format!("{name} on this computer answers to everyone"),
        text: format!("{}. {}.", line.text.trim_end_matches('.'), line.details),
        advice: format!("Close {name} to the network"),
        steps: vec![format!("Open the settings of {name}."), "Let it listen to 127.0.0.1 only. Then this computer can still use it, and nobody else.".into(), format!("Start {name} again. {AGAIN}")],
        ..Todo::default()
    }
}

pub fn forward_todo(forward: &Forward, device: &str, router: &str) -> Todo {
    Todo {
        what: What::Forward,
        title: format!("The whole Internet can reach {device}"),
        text: "Your router lets everybody in at this door. If you don't use it when you are away, close it.".into(),
        advice: "Close this door".into(),
        steps: vec![
            format!("Open the page of your router: type {router} into the address line of your browser."),
            format!("Look for port forwarding or UPnP, and remove the entry for port {}.", forward.outside),
            format!("{AGAIN} If the door is open again later, the device opens it by itself: turn off the access from outside in its own settings."),
        ],
        ..Todo::default()
    }
}

pub fn new_todo(title: &str, first: u64) -> Todo {
    Todo {
        what: What::New,
        title: format!("New in your network: {title}"),
        text: format!("It came {}. A guest, or something new of yours?", ago(first)),
        advice: "Find out whose it is".into(),
        steps: vec![
            "Look at its name, its maker and its doors on this page. Often that is enough.".into(),
            "Ask the others at home whether it is theirs.".into(),
            "Nobody knows it? Change the password of your Wi-Fi. Then your own devices have to sign in again, and a stranger stays outside.".into(),
        ],
        ..Todo::default()
    }
}

/// The first evening, everything is new.
pub fn many_todo(new: usize) -> Todo {
    Todo {
        what: What::Many,
        title: format!("I don't know {new} of your devices yet"),
        text: "Tell me which ones are yours. After that, a stranger stands out.".into(),
        ..Todo::default()
    }
}

pub fn changed_new(name: &str) -> String {
    format!("{name} is new in your network")
}
pub fn changed_name(name: &str) -> String {
    format!("You know {name}")
}
pub fn changed_door(name: &str) -> String {
    format!("{name} has closed a door that worried")
}
pub fn changed_forward(name: &str) -> String {
    format!("Your router has closed the door to {name}")
}

pub fn no_forwards(answered: bool) -> Line {
    let text = if answered { "No program has opened a door in your router" } else { "Your router doesn't tell which doors programs have opened in it" };
    Line { id: None, level: Level::Fine, text: text.into(), details: "Doors that somebody opened by hand in the settings of the router don't show up here".into() }
}

pub fn ago(seconds: u64) -> String {
    let (n, unit) = match seconds {
        0..60 => return "just now".into(),
        60..3600 => (seconds / 60, "minute"),
        3600..86400 => (seconds / 3600, "hour"),
        _ => (seconds / 86400, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_door_has_its_sentence() {
        for port in network::doors::PORTS {
            assert!(door(port).is_some(), "{port}");
        }
    }

    #[test]
    fn every_door_that_worries_has_its_advice() {
        for port in network::doors::PORTS {
            assert_eq!(door(port).unwrap().0 == Level::Look, door_todo(port, "“Hall”").is_some_and(|todo| todo.steps.len() == 3 && !todo.text.ends_with("..")), "{port}");
        }
        assert!(door_todo(1, "x").is_none());
    }

    #[test]
    fn guesses() {
        assert_eq!(kind("", &[80], true, false), Kind::Router);
        assert_eq!(kind("_ipp._tcp", &[80, 631], false, false), Kind::Printer);
        assert_eq!(kind("", &[80, 554], false, false), Kind::Camera);
        assert_eq!(kind("", &[], false, true), Kind::Phone);
        assert_eq!(kind("", &[], false, false), Kind::Other);
    }

    #[test]
    fn only_what_can_help_is_offered() {
        // On a Mac, neither the switch nor another try helps a version without a signature.
        for just_now in [true, false] {
            let page = hidden(true, false, just_now);
            assert!(!page.settings && !page.waiting && !page.again && page.points.is_empty(), "{page:?}");
        }
        assert!(hidden(true, true, false).settings && hidden(true, true, false).again);
        assert!(hidden(true, true, true).waiting);
        // Other systems don't ask for a signature.
        assert_eq!(hidden(false, false, false), hidden(false, true, false));
        assert!(hidden(false, false, false).again);
    }

    #[test]
    fn the_question_only_counts_what_there_is() {
        assert!(!question(254, 0).text.contains("met"));
        assert!(question(254, 1).text.ends_with("met one device in it."));
        assert!(question(254, 5).text.ends_with("met 5 devices in it."));
    }

    #[test]
    fn headlines() {
        assert_eq!((headline(0).as_str(), headline(1).as_str(), headline(3).as_str()), ("All fine", "One thing to look at", "3 things to look at"));
        assert_eq!(more(3, 14, Some(240)), "Nothing else stands out. Last look: 4 minutes ago.");
        assert_eq!(more(0, 14, Some(5)), "14 devices, and you know all of them. Last look: just now.");
        assert_eq!(more(0, 0, None), "");
        assert_eq!((ago(5), ago(60), ago(7200), ago(86400 * 3)), ("just now".into(), "1 minute ago".into(), "2 hours ago".into(), "3 days ago".into()));
    }
}
