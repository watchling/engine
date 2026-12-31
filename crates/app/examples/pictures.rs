//! Pictures of every page, with a made-up home, to look at before and after a change. Nothing shows up on the screen:
//! cargo run -p app --example pictures -- FOLDER

#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

#[path = "../src/look.rs"]
mod look;
#[path = "../src/view.rs"]
mod view;

fn start_service() -> std::io::Result<()> {
    Ok(())
}

use gpui::{AppContext, HeadlessAppContext, px, size};
use gpui_component::{Root, Theme, ThemeMode};
use link::{Answer, Card, Change, Kind, Level, Line, Network, Page, Report, Todo, What};
use std::path::PathBuf;
use std::sync::Arc;

fn words(all: &[&str]) -> Vec<String> {
    all.iter().map(|words| (*words).into()).collect()
}

fn line(level: Level, text: &str, details: &str) -> Line {
    Line { id: Some(text.into()), level, text: text.into(), details: details.into() }
}

fn home(fine: bool) -> Report {
    let card = |id: &str, kind, title: &str, about: &str, present| Card { id: id.into(), kind, title: title.into(), about: about.into(), seen: format!("First seen 12 days ago, {}", if present { "here now" } else { "last seen 3 hours ago" }), details: "192.168.1.31 · 50:a6:d8:00:00:07".into(), known: true, own: id == "mac", present, lines: Vec::new() };
    let level = if fine { Level::Fine } else { Level::Look };
    let camera = Card {
        lines: vec![
            line(level, "It can be controlled over the network without any encryption. Turn Telnet off in its settings, if you can", "Port 23 (Telnet)"),
            Line { id: None, ..line(Level::Fine, "Anyone on this network can open its web page", "Port 80 (web page), it says: IP Camera") },
        ],
        ..card("camera", Kind::Camera, "Camera in the hall", "Camera, made by TP-Link Systems Inc.", true)
    };
    let devices = vec![
        camera,
        Card { known: fine, ..card("new", Kind::Phone, "Phone or tablet", "Most likely a phone or tablet. It uses a made-up hardware address, as phones do, so its maker is unknown", true) },
        card("kitchen", Kind::Tv, "Kitchen speaker", "TV or speaker, made by Sonos, Inc.", true),
        card("lamps", Kind::Home, "Lamp bridge", "Smart home device, made by Signify B.V.", true),
        card("laptop", Kind::Computer, "Laptop", "Computer or storage, made by Dell Inc.", true),
        card("router", Kind::Router, "Router", "Router, made by AVM GmbH", true),
        card("nas", Kind::Computer, "Storage in the cellar", "Computer or storage, made by Synology Incorporated", true),
        card("mac", Kind::Computer, "This computer", "The one that Watchling runs on", true),
        card("heat", Kind::Home, "Thermostat", "Smart home device, made by tado GmbH", true),
        card("tv", Kind::Tv, "TV, living room", "TV or speaker, made by LG Electronics", true),
        card("printer", Kind::Printer, "Printer", "Printer, made by Brother Industries, LTD.", false),
        card("tablet", Kind::Phone, "Tablet", "Phone or tablet", false),
    ];
    let todo = |what, device: &str, kind, title: &str, text: &str, advice: &str, steps: &[&str]| Todo { what, id: format!("{device} {title}"), device: Some(device.into()), kind, title: title.into(), text: text.into(), advice: advice.into(), steps: words(steps) };
    let todo = vec![
        todo(What::Forward, "nas", Kind::Computer, "The whole Internet can reach “Storage in the cellar”", "Your router lets everybody in at this door. If you don't use it when you are away, close it.", "Close this door", &["Open the page of your router: type 192.168.1.1 into the address line of your browser.", "Look for port forwarding or UPnP, and remove the entry for port 5001.", "Come back and press Check again. If the door is open again later, the device opens it by itself: turn off the access from outside in its own settings."]),
        todo(What::Door, "camera", Kind::Camera, "“Camera in the hall” has an old, unsafe door open", "It can be controlled over the network without any encryption. Turn Telnet off in its settings, if you can.", "Turn off its old, unsafe door", &["Open the page of the device, or its app.", "Look for Telnet under Network or Advanced, and turn it off.", "Come back and press Check again. If there is no such setting, an update of the device may bring it."]),
        Todo { id: "new".into(), ..todo(What::New, "new", Kind::Phone, "New in your network: Phone or tablet", "It came 40 minutes ago. A guest, or something new of yours?", "Find out whose it is", &["Look at its name, its maker and its doors on this page. Often that is enough.", "Ask the others at home whether it is theirs.", "Nobody knows it? Change the password of your Wi-Fi. Then your own devices have to sign in again, and a stranger stays outside."]) },
    ];
    let change = |text: &str, when: &str| Change { text: text.into(), when: when.into() };
    Report {
        number: 1,
        level,
        headline: if fine { "All fine" } else { "3 things to look at" }.into(),
        more: if fine { "12 devices, and you know all of them. Last look: just now." } else { "Nothing else stands out. Last look: 4 minutes ago." }.into(),
        todo: if fine { Vec::new() } else { todo },
        lately: vec![change("Your router has closed the door to “Storage in the cellar”", "20 minutes ago"), change("“Camera in the hall” has closed a door that worried", "3 hours ago"), change("You know “Alex's phone”", "3 hours ago")],
        network: Some(Network { id: "home".into(), name: "192.168.1.0/24, behind the router 192.168.1.1 (AVM GmbH)".into(), question: None, hidden: None, allowed: true }),
        looking: false,
        devices,
        inside: if fine { vec![line(Level::Fine, "No program has opened a door in your router", "Doors that somebody opened by hand in the settings of the router don't show up here")] } else { vec![line(Level::Look, "The whole Internet can reach “Storage in the cellar”. Is that what you want?", "TCP port 5001 of your router leads to 192.168.1.20:5001, asked for by: DSM")] },
        here: vec![Line { id: None, ..line(Level::Fine, "rapportd answers to everyone on this network", "Port 49152") }, line(Level::Fine, "postgres: a database on this computer answers to everyone on this network. Let it listen to 127.0.0.1 only", "Port 5432 (database)"), Line { id: None, ..line(Level::Fine, "node only answers to this computer", "Port 3000 (web page), 5173, 9229") }],
    }
}

fn before(hidden: bool) -> Report {
    let ask = Page {
        title: "May I look around in your network?".into(),
        text: "Then I can tell you which devices are in it, and which of their doors are open. This computer has already met 5 devices in it.".into(),
        points: words(&["I knock at up to 254 addresses, one door after the other. That takes about half a minute.", "Everything stays here. Nothing is sent to the Internet, and you need no account."]),
        never: words(&["I never try a password, and never change anything on a device."]),
        note: "Only say yes at home, or where you are responsible for the network. Say no in a café, at work, and where machines, medical devices or building controls are connected. You can change your answer at any time.".into(),
        settings: false,
        waiting: false,
        again: false,
    };
    let settings = Page {
        title: "Your Mac still hides the network from me".into(),
        text: "You said yes, and now your Mac wants to hear it, too. Until then I can't see any device.".into(),
        points: words(&["Open the settings with the button below, and choose Local Network under Privacy & Security.", "Turn on the switch next to Watchling. It isn't in the list? Press + and choose Watchling.", "Come back here. I go on by myself."]),
        never: Vec::new(),
        note: "Older Macs have no + there. Then press Try again, and your Mac should ask you itself.".into(),
        settings: true,
        waiting: false,
        again: true,
    };
    let network = Network { id: String::new(), name: "192.168.1.0/24, behind the router 192.168.1.1".into(), question: (!hidden).then_some(ask), hidden: hidden.then_some(settings), allowed: false };
    Report { number: 1, level: Level::Look, network: Some(network), devices: Vec::new(), todo: Vec::new(), lately: Vec::new(), ..home(true) }
}

/// The same on a Mac, but in a version without a signature.
fn unsigned() -> Report {
    let mut all = before(true);
    let page = Page {
        title: "This version can't see your devices on a Mac".into(),
        text: "macOS shows the devices on a network only to apps with a signature from Apple. This test version has none, and no switch in the settings changes that.".into(),
        note: "I still check this computer: which of its programs answer to others on this network.".into(),
        ..Page::default()
    };
    all.network = all.network.map(|network| Network { hidden: Some(page), ..network });
    all
}

fn main() {
    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder for the pictures"));
    std::fs::create_dir_all(&folder).unwrap();
    let mut cx = HeadlessAppContext::with_platform(gpui_platform::current_platform(true).text_system(), Arc::new(()), gpui_platform::current_headless_renderer);
    cx.update(gpui_component::init);
    for (name, wide, place, report, dark) in [
        ("overview", true, "", Some(home(false)), false),
        ("overview-dark", true, "", Some(home(false)), true),
        ("overview-narrow", false, "", Some(home(false)), false),
        ("fine", true, "", Some(home(true)), false),
        ("ask", true, "", Some(before(false)), false),
        ("ask-narrow", false, "", Some(before(false)), false),
        ("hidden", true, "", Some(before(true)), false),
        ("hidden-dark", true, "", Some(before(true)), true),
        ("unsigned", true, "", Some(unsigned()), false),
        ("unsigned-dark", true, "", Some(unsigned()), true),
        ("unsigned-narrow", false, "", Some(unsigned()), false),
        ("devices", true, "devices", Some(home(false)), false),
        ("device", true, "camera", Some(home(false)), false),
        ("device-narrow", false, "camera", Some(home(false)), false),
        ("device-new", true, "new", Some(home(false)), false),
        ("computer", true, "computer", Some(home(true)), false),
        ("outside", true, "outside", Some(home(false)), false),
        ("nobody", true, "", None, false),
    ] {
        cx.update(|cx| {
            Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
            look::paint(cx);
        });
        let window = cx
            .open_window(if wide { size(px(1120.), px(720.)) } else { size(px(480.), px(900.)) }, |window, cx| {
                let nowhere = std::env::temp_dir().join("watchling-pictures-nowhere");
                let main = cx.new(|cx| view::Main::new(nowhere, window, cx));
                main.update(cx, |main, cx| main.show(report.map(|report| Answer::Report(Box::new(report))), place, window, cx));
                cx.new(|cx| Root::new(main, window, cx))
            })
            .unwrap();
        cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx)).unwrap();
        cx.capture_screenshot(window.into()).unwrap().save(folder.join(format!("{name}.png"))).unwrap();
        cx.update_window(window.into(), |_, window, _| window.remove_window()).unwrap();
    }
}
