//! Which doors a device leaves open: a normal attempt to connect, to a short list of ports.

use crate::web;
use event::{Door, Words};
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddrV4, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// Remote access, file sharing, web pages, cameras, databases, printers and the smart home. What each means is in
/// `watchling/src/say.rs`. Left out on purpose: whatever steers machines.
pub const PORTS: [u16; 34] = [
    21, 22, 23, 80, 139, 443, 445, 515, 548, 554, 631, 1433, 1883, 2049, 2323, 2375, 3000, 3306, 3389, 5000, 5432, 5555, 5900, 6379, 8000, 8080, 8123, 8443, 8883, 9100, 9200, 11211, 27017, 37777,
];
const WEB: [u16; 6] = [80, 3000, 5000, 8000, 8080, 8123];

const WAIT: Duration = Duration::from_millis(600);

/// One door after the other. `page` hears the title of a web page.
pub fn open(ip: Ipv4Addr, stop: &AtomicBool, page: &mut dyn FnMut(Words)) -> Vec<Door> {
    let mut open = Vec::new();
    for port in PORTS {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        thread::sleep(web::REST);
        let to = SocketAddrV4::new(ip, port);
        if let Ok(mut stream) = TcpStream::connect_timeout(&to.into(), WAIT) {
            let says = if port == 22 || port == 21 { greeting(&mut stream) } else { None };
            if WEB.contains(&port)
                && let Some(title) = web::ask_on(stream, to, "GET", "/", "", "").filter(|page| page.status < 400).and_then(|page| web::title(&page.body))
                && let Some(title) = Words::new(&title).some()
            {
                page(title);
            }
            open.push(Door { port, says });
        }
    }
    open
}

/// The first line that it says by itself.
fn greeting(stream: &mut TcpStream) -> Option<Words> {
    let said = web::answer(stream, Instant::now() + Duration::from_millis(800), 256);
    // Polite to those that write down who left without a word.
    let _ = stream.write_all(b"\r\n");
    Words::bytes(said.split(|b| *b == b'\n').next()?).some()
}
