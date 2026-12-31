//! Every sentence that a user reads, in one place, so that somebody can translate it.
//! For people who have never opened a terminal. Technical words go into the details.

use event::{Forward, Program};
use link::{Level, Line};

pub const NO_NETWORK: &str = "This computer isn't connected to a home or office network";
pub const LOOKING: &str = "Looking around your network…";
pub const WAITING: &str = "Watchling needs your answer before it looks around";
pub const LISTENING: &str = "Only listening. Watchling doesn't knock at the devices of this network";
pub const PERMISSION: &str = "One moment. If your system asks whether Watchling may find devices on your network, please allow it";
pub const HIDDEN: &str = "Your system hides the network from Watchling. On a Mac, allow it in System Settings, under Privacy & Security, Local Network. Then try again";
pub const ONLY_LISTENING: &str = ". Only listening";
pub const FINE: &str = "All fine";
pub const TOO_LARGE: &str = "This network is too large to knock at every address, so Watchling only listens";
pub const NOT_THIS_NETWORK: &str = "This computer is now on another network. Please look again.";
pub const NOT_ALLOWED: &str = "You haven't allowed that for this network yet";
pub const UNKNOWN: &str = "This device or door isn't on the list any more";

pub fn question(network: &str, addresses: u32, seen: usize) -> String {
    let met = match seen {
        0 => String::new(),
        1 => " This computer has already met one device there.".into(),
        n => format!(" This computer has already met {n} devices there."),
    };
    format!(
        "May Watchling look around in the network {network}? It knocks at up to {addresses} addresses, one door after the other, and never tries a password.{met} Only say yes at home, or where you are responsible for the network. Say no in a café, at work, and where machines, medical devices or building controls are connected."
    )
}

pub fn headline(new: usize, doors: usize) -> String {
    let devices = match new {
        0 => None,
        1 => Some("one new device".to_string()),
        n => Some(format!("{n} new devices")),
    };
    let doors = match doors {
        0 => None,
        1 => Some("one door to check".to_string()),
        n => Some(format!("{n} doors to check")),
    };
    match (devices, doors) {
        (None, None) => FINE.into(),
        (Some(one), None) | (None, Some(one)) => format!("Look at this: {one}"),
        (Some(devices), Some(doors)) => format!("Look at this: {devices} and {doors}"),
    }
}

/// What it is, from what it offers and which doors are open. A guess, and never more than that.
pub fn kind(offers: &str, doors: &[u16], router: bool, made_up: bool) -> &'static str {
    let offers = offers.to_ascii_lowercase();
    let any = |words: &[&str]| words.iter().any(|word| offers.contains(word));
    let open = |ports: &[u16]| ports.iter().any(|port| doors.contains(port));
    if router || any(&["internetgatewaydevice"]) {
        "Router"
    } else if any(&["_ipp", "_printer", "_pdl-datastream", "_scanner", ":printer:"]) || open(&[9100, 515]) {
        "Printer"
    } else if any(&["_axis-video", "_rtsp", "_onvif", "digitalsecuritycamera"]) || open(&[554, 37777]) {
        "Camera"
    } else if any(&["_hap.", "_homekit", "_matter", "_hue", "_shelly", "_esphomelib", "_home-assistant", "_miio", ":light", ":binarylight"]) || open(&[8123, 1883]) {
        "Smart home device"
    } else if any(&["_googlecast", "_androidtvremote", "mediarenderer", "_roku", "_amzn-wplay", "_sonos", "_spotify-connect"]) {
        "TV or speaker"
    } else if any(&["_smb", "_afpovertcp", "_adisk", "_nfs", "_workstation", "_rfb", "_ssh", "mediaserver"]) || open(&[445, 548, 3389, 139, 2049]) {
        "Computer or storage"
    } else if any(&["_apple-mobdev2", "_companion-link", "_airplay", "_raop"]) {
        "Apple device"
    } else if made_up {
        "Phone or tablet, most likely"
    } else {
        "Device"
    }
}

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
    fn guesses() {
        assert_eq!(kind("", &[80], true, false), "Router");
        assert_eq!(kind("_ipp._tcp", &[80, 631], false, false), "Printer");
        assert_eq!(kind("", &[80, 554], false, false), "Camera");
        assert_eq!(kind("", &[], false, true), "Phone or tablet, most likely");
        assert_eq!(kind("", &[], false, false), "Device");
    }

    #[test]
    fn the_question_only_counts_what_there_is() {
        assert!(!question("n", 254, 0).contains("met"));
        assert!(question("n", 254, 1).contains("met one device there. Only"));
        assert!(question("n", 254, 5).contains("met 5 devices there. Only"));
    }

    #[test]
    fn headlines() {
        assert_eq!(headline(0, 0), "All fine");
        assert_eq!(headline(1, 0), "Look at this: one new device");
        assert_eq!(headline(3, 2), "Look at this: 3 new devices and 2 doors to check");
        assert_eq!((ago(5), ago(60), ago(7200), ago(86400 * 3)), ("just now".into(), "1 minute ago".into(), "2 hours ago".into(), "3 days ago".into()));
    }
}
