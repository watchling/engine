//! How devices describe themselves (UPnP), and which ports the router forwards. Programs and games open these by
//! themselves, and nobody hears about it.

use crate::web::{self, own_address, own_path};
use crate::Network;
use event::{Fact, Forward, Source, Words};
use roxmltree::Document;
use std::collections::{BTreeMap, BTreeSet};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const EVERYONE: (Ipv4Addr, u16) = (Ipv4Addr::new(239, 255, 255, 250), 1900);
const MOST_FORWARDS: u16 = 256;
/// For the whole list of a slow router.
const LONGEST: Duration = Duration::from_secs(60);

/// What a device says about itself. Then, if it is the router: which ports it forwards, or `None` if it doesn't tell.
pub fn ask(ip: Ipv4Addr, urls: &BTreeSet<String>, is_router: bool, stop: &AtomicBool, sink: &(dyn Fn(Fact) + Sync)) -> Option<Vec<Forward>> {
    let mut control = None;
    for (to, path) in urls.iter().take(3).filter_map(|url| own_address(url, ip)) {
        let Some(page) = web::ask(to, "GET", &path, "", "").filter(|page| page.status == 200) else { continue };
        let Some(described) = describe(&String::from_utf8_lossy(&page.body)) else { continue };
        for service in described.kinds {
            sink(Fact::Offers { ip, service });
        }
        if let Some(name) = described.name {
            sink(Fact::Name { ip, source: Source::Described, name });
        }
        control = control.or(described.control.map(|(service, path)| (to, service, path)));
    }
    let (to, service, path) = control.filter(|_| is_router)?;
    list(to, &service, &path, stop)
}

/// Who is there, and where is your description?
pub fn search(network: &Network, stop: &AtomicBool) -> std::io::Result<BTreeMap<Ipv4Addr, BTreeSet<String>>> {
    let socket = UdpSocket::bind((network.ip, 0))?;
    socket.set_read_timeout(Some(Duration::from_millis(100)))?;
    let mut found: BTreeMap<Ipv4Addr, BTreeSet<String>> = BTreeMap::new();
    let mut questions = ["ssdp:all", "upnp:rootdevice", "urn:schemas-upnp-org:device:InternetGatewayDevice:1"].iter();
    let (start, mut asked, mut buffer) = (Instant::now(), 0, [0; 2048]);
    while start.elapsed() < Duration::from_secs(4) && !stop.load(Ordering::Relaxed) {
        // We listen between the questions. If not, a few devices that talk a lot drown the answer of the router.
        if start.elapsed() >= Duration::from_millis(150) * asked
            && let Some(what) = questions.next()
        {
            let question = format!("M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {what}\r\n\r\n");
            let _ = socket.send_to(question.as_bytes(), EVERYONE);
            asked += 1;
        }
        let Ok((n, SocketAddr::V4(from))) = socket.recv_from(&mut buffer) else { continue };
        let text = String::from_utf8_lossy(buffer.get(..n).unwrap_or_default()).into_owned();
        let url = text.lines().find_map(|line| line.split_once(':').filter(|(key, _)| key.eq_ignore_ascii_case("location")).map(|(_, url)| url.trim().to_string()));
        if let Some(url) = url && network.has(*from.ip()) && *from.ip() != network.ip {
            let urls = found.entry(*from.ip()).or_default();
            if urls.len() < 8 {
                urls.insert(url);
            }
        }
    }
    Ok(found)
}

#[derive(Default)]
struct Described {
    name: Option<Words>,
    kinds: Vec<Words>,
    /// The service that knows the forwarded ports, and where to ask it.
    control: Option<(String, String)>,
}

fn describe(xml: &str) -> Option<Described> {
    // It refuses documents that define their own abbreviations, with which a small file can fill all memory.
    let document = Document::parse(xml.trim_start_matches('\u{feff}').trim()).ok()?;
    let text = |name: &str| document.descendants().find(|node| node.tag_name().name() == name).and_then(|node| node.text());
    let mut described = Described { name: text("friendlyName").and_then(|name| Words::new(name).some()), ..Described::default() };
    for kind in document.descendants().filter(|node| node.tag_name().name() == "deviceType").filter_map(|node| node.text()).take(8) {
        described.kinds.push(Words::new(kind));
    }
    for service in document.descendants().filter(|node| node.tag_name().name() == "service") {
        let of = |name: &str| service.children().find(|node| node.tag_name().name() == name).and_then(|node| node.text()).map(str::trim);
        if let (Some(kind), Some(url)) = (of("serviceType"), of("controlURL"))
            && ["urn:schemas-upnp-org:service:WANIPConnection:1", "urn:schemas-upnp-org:service:WANIPConnection:2", "urn:schemas-upnp-org:service:WANPPPConnection:1"].contains(&kind)
        {
            // Some give the whole address. We only take the path, and ask the same device.
            let path = url.strip_prefix("http://").map_or_else(|| format!("/{}", url.trim_start_matches('/')), |rest| rest.find('/').and_then(|at| rest.get(at..)).unwrap_or("/").to_string());
            described.control = own_path(&path).map(|path| (kind.to_string(), path));
        }
    }
    Some(described)
}

/// One after the other, until the router says that there are no more. `None` if it doesn't answer at all.
fn list(router: SocketAddrV4, service: &str, path: &str, stop: &AtomicBool) -> Option<Vec<Forward>> {
    let (mut all, end) = (Vec::new(), Instant::now() + LONGEST);
    for index in 0..MOST_FORWARDS {
        if stop.load(Ordering::Relaxed) || Instant::now() > end {
            break;
        }
        let body = format!(
            "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:GetGenericPortMappingEntry xmlns:u=\"{service}\"><NewPortMappingIndex>{index}</NewPortMappingIndex></u:GetGenericPortMappingEntry></s:Body></s:Envelope>"
        );
        let more = format!("Content-Type: text/xml; charset=\"utf-8\"\r\nSOAPAction: \"{service}#GetGenericPortMappingEntry\"\r\n");
        let page = web::ask(router, "POST", path, &more, &body);
        match page {
            Some(page) if page.status == 200 => match entry(&String::from_utf8_lossy(&page.body)) {
                // Some start again from the beginning.
                Some(forward) if !all.contains(&forward) => all.push(forward),
                _ => break,
            },
            // "There are no more" is an error, too.
            Some(page) if page.status == 500 => break,
            _ if all.is_empty() => return None,
            _ => break,
        }
    }
    Some(all)
}

fn entry(xml: &str) -> Option<Forward> {
    let document = Document::parse(xml.trim()).ok()?;
    let text = |name: &str| document.descendants().find(|node| node.tag_name().name() == name).map(|node| node.text().unwrap_or_default().trim());
    Some(Forward {
        outside: text("NewExternalPort")?.parse().ok()?,
        to: text("NewInternalClient")?.parse().ok()?,
        inside: text("NewInternalPort")?.parse().ok()?,
        tcp: text("NewProtocol")?.eq_ignore_ascii_case("tcp"),
        asked_by: Words::new(text("NewPortMappingDescription").unwrap_or_default()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUTER: &str = r#"<?xml version="1.0"?><root xmlns="urn:schemas-upnp-org:device-1-0"><device><deviceType>urn:schemas-upnp-org:device:InternetGatewayDevice:1</deviceType><friendlyName>Home Box</friendlyName><deviceList><device><deviceType>urn:schemas-upnp-org:device:WANDevice:1</deviceType><serviceList><service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL>ctl/IPConn</controlURL></service></serviceList></device></deviceList></device></root>"#;

    #[test]
    fn a_router_describes_itself() {
        let router = describe(ROUTER).unwrap();
        assert_eq!(router.name.unwrap().as_str(), "Home Box");
        assert_eq!(router.kinds.len(), 2);
        assert_eq!(router.control.unwrap(), ("urn:schemas-upnp-org:service:WANIPConnection:1".into(), "/ctl/IPConn".into()));
        let elsewhere = describe(&ROUTER.replace("ctl/IPConn", "http://evil.example/x")).unwrap();
        assert_eq!(elsewhere.control.unwrap().1, "/x", "only the path counts, and we ask the same device");
        assert!(describe(&ROUTER.replace("ctl/IPConn", "/x\r\nHost: evil")).unwrap().control.is_none());
    }

    #[test]
    fn garbage_and_bombs() {
        let bomb = r#"<!DOCTYPE x [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;">]><root><friendlyName>&b;</friendlyName></root>"#;
        for bad in ["", "<", "<root>", bomb, "\0\0\0", "<a/><b/>"] {
            assert!(describe(bad).is_none(), "{bad}");
        }
        assert!(describe("<root/>").unwrap().name.is_none());
        // Deep enough to run out of memory for calls, if somebody reads it with one call for each level.
        let _ = describe(&"<a>".repeat(200_000));
    }

    #[test]
    fn forwarded_ports() {
        let xml = r#"<s:Envelope xmlns:s="x"><s:Body><u:R xmlns:u="y"><NewRemoteHost></NewRemoteHost><NewExternalPort>32400</NewExternalPort><NewProtocol>TCP</NewProtocol><NewInternalPort>32400</NewInternalPort><NewInternalClient>192.168.1.20</NewInternalClient><NewPortMappingDescription>Plex</NewPortMappingDescription></u:R></s:Body></s:Envelope>"#;
        assert_eq!(entry(xml).unwrap(), Forward { outside: 32400, to: Ipv4Addr::new(192, 168, 1, 20), inside: 32400, tcp: true, asked_by: Words::new("Plex") });
        for (from, to) in [("32400", "99999"), ("192.168.1.20", "nobody"), ("NewProtocol", "Other")] {
            assert!(entry(&xml.replace(from, to)).is_none());
        }
    }
}
