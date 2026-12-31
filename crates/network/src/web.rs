//! Just enough of HTTP to read the title of a page and to ask a router. A normal library follows wherever a server
//! sends it. This one only ever talks to the address that it is given, for a few seconds and up to a limit.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

const MOST: usize = 256 << 10;
const LONGEST: Duration = Duration::from_secs(4);
/// Between two questions to the same device.
pub const REST: Duration = Duration::from_millis(20);

pub struct Page {
    pub status: u16,
    pub body: Vec<u8>,
}

/// `more` are further header lines, each with its end.
pub fn ask(to: SocketAddrV4, method: &str, path: &str, more: &str, body: &str) -> Option<Page> {
    // Never one question right after the other.
    thread::sleep(REST);
    ask_on(TcpStream::connect_timeout(&to.into(), Duration::from_secs(2)).ok()?, to, method, path, more, body)
}

/// The same, on a connection that is already open.
pub fn ask_on(mut stream: TcpStream, to: SocketAddrV4, method: &str, path: &str, more: &str, body: &str) -> Option<Page> {
    let end = Instant::now() + LONGEST;
    stream.set_write_timeout(Some(Duration::from_secs(2))).ok()?;
    let length = if body.is_empty() { String::new() } else { format!("Content-Length: {}\r\n", body.len()) };
    // In one piece: simple devices only read the first one.
    let question = format!("{method} {path} HTTP/1.1\r\nHost: {to}\r\nConnection: close\r\nUser-Agent: Watchling\r\n{more}{length}\r\n{body}");
    stream.write_all(question.as_bytes()).ok()?;
    read(&answer(&mut stream, end, MOST))
}

/// Everything up to a limit in size and time. A device that sends one byte per second doesn't keep us waiting.
pub fn answer(stream: &mut TcpStream, end: Instant, most: usize) -> Vec<u8> {
    let (mut all, mut buffer) = (Vec::new(), [0; 4096]);
    while all.len() < most {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() || stream.set_read_timeout(Some(left)).is_err() {
            break;
        }
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => all.extend_from_slice(buffer.get(..n).unwrap_or_default()),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    all.truncate(most);
    all
}

fn read(all: &[u8]) -> Option<Page> {
    let head = all.windows(4).position(|end| end == b"\r\n\r\n")?;
    let text = String::from_utf8_lossy(all.get(..head)?).to_ascii_lowercase();
    let status = text.strip_prefix("http/1.")?.split(' ').nth(1)?.parse().ok()?;
    let body = all.get(head + 4..)?;
    let body = if text.lines().any(|line| line.starts_with("transfer-encoding:") && line.contains("chunked")) { joined(body) } else { body.to_vec() };
    Some(Page { status, body })
}

/// A body that comes in pieces, each with its length before it.
fn joined(mut rest: &[u8]) -> Vec<u8> {
    let mut all = Vec::new();
    while let Some(end) = rest.windows(2).position(|end| end == b"\r\n") {
        let size = rest.get(..end).and_then(|line| std::str::from_utf8(line).ok()).and_then(|line| usize::from_str_radix(line.split(';').next()?.trim(), 16).ok());
        let Some(size) = size.filter(|size| *size > 0) else { break };
        let after = rest.get(end + 2..).unwrap_or_default();
        all.extend_from_slice(after.get(..size).unwrap_or(after));
        rest = size.checked_add(2).and_then(|next| after.get(next..)).unwrap_or_default();
    }
    all
}

/// What stands between `<title>` and `</title>`.
pub fn title(body: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(body);
    let lower = text.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let start = start + lower.get(start..)?.find('>')? + 1;
    let end = start + lower.get(start..)?.find("</title").unwrap_or(200);
    let title = text.get(start..end).or_else(|| text.get(start..))?;
    Some([("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&nbsp;", " "), ("&amp;", "&")].iter().fold(title.to_string(), |t, (from, to)| t.replace(from, to)))
}

/// The port and path of `http://192.168.1.1:5000/root.xml`, but only if it leads to `ip`. A device must not send us elsewhere.
pub fn own_address(url: &str, ip: Ipv4Addr) -> Option<(SocketAddrV4, String)> {
    let rest = url.trim().strip_prefix("http://").or_else(|| url.trim().strip_prefix("HTTP://"))?;
    let (host, path) = rest.find('/').and_then(|at| rest.split_at_checked(at)).unwrap_or((rest, "/"));
    let (host, port) = host.split_once(':').unwrap_or((host, "80"));
    (host.parse() == Ok(ip)).then_some((SocketAddrV4::new(ip, port.parse().ok()?), own_path(path)?))
}

/// A path without anything that would start another line in our question.
pub fn own_path(path: &str) -> Option<String> {
    let fine = path.starts_with('/') && path.len() < 1000 && path.bytes().all(|b| b.is_ascii_graphic());
    fine.then(|| path.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn answers() {
        let page = read(b"HTTP/1.1 200 OK\r\nServer: x\r\n\r\n<html><TITLE lang=en>\n My &amp; Camera </title>").unwrap();
        assert_eq!((page.status, title(&page.body).unwrap().trim()), (200, "My & Camera"));
        let page = read(b"HTTP/1.1 500 No\r\nTransfer-Encoding: Chunked\r\n\r\n3\r\nabc\r\n2;x=y\r\nde\r\n0\r\n\r\n").unwrap();
        assert_eq!((page.status, page.body.as_slice()), (500, &b"abcde"[..]));
        for bad in [&b""[..], b"\r\n\r\n", b"HTTP/1.1\r\n\r\n", b"HTTP/1.1 abc\r\n\r\n", b"SSH-2.0-x\r\n\r\n", b"HTTP/1.1 200 OK\r\n"] {
            assert!(read(bad).is_none());
        }
        for bad in ["ffffffffffffffff\r\nab", "zz\r\nab", "5\r\n", "\r\n", "-1\r\nab"] {
            assert!(joined(bad.as_bytes()).len() <= 2, "{bad}");
        }
        for bad in ["<title", "<title>", "<TITLE>İ</title>", "</title><title>é"] {
            let _ = title(bad.as_bytes());
        }
    }

    #[test]
    fn nobody_sends_us_elsewhere() {
        let ip = Ipv4Addr::new(192, 168, 1, 1);
        assert_eq!(own_address("http://192.168.1.1:5000/root.xml", ip), Some((SocketAddrV4::new(ip, 5000), "/root.xml".into())));
        assert_eq!(own_address("http://192.168.1.1", ip), Some((SocketAddrV4::new(ip, 80), "/".into())));
        for bad in ["http://192.168.1.2/", "http://evil.example/", "http://192.168.1.1@evil.example/", "https://192.168.1.1/", "file:///etc/passwd", "http://192.168.1.1:99999/", "http://192.168.1.1/a\r\nX: y", "http://192.168.1.1/a b", ""] {
            assert_eq!(own_address(bad, ip), None, "{bad}");
        }
    }

    /// A device that never stops sending, and one that sends a byte now and then.
    #[test]
    fn limits_in_size_and_time() {
        for (wait, piece) in [(0, vec![b'x'; 65536]), (300, vec![b'x'])] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let SocketAddrV4 { .. } = match listener.local_addr().unwrap() { std::net::SocketAddr::V4(a) => a, _ => panic!() };
            let port = listener.local_addr().unwrap().port();
            thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                while stream.write_all(&piece).is_ok() {
                    thread::sleep(Duration::from_millis(wait));
                }
            });
            let start = Instant::now();
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            let got = answer(&mut stream, start + Duration::from_secs(1), 100_000);
            assert!(got.len() <= 100_000 && start.elapsed() < Duration::from_secs(3), "{} {:?}", got.len(), start.elapsed());
        }
    }
}
