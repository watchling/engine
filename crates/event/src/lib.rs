//! What Watchling sees, in one shape for everything. Sensors make events, and everything else only knows events.
//!
//! Whatever a device says about itself is a lie until checked. So its words only exist as [`Words`], which are harmless
//! to show: one short line, without control characters.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::net::Ipv4Addr;
use std::str::FromStr;

/// Goes up when an older reader would misunderstand an event.
pub const FORMAT: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub format: u32,
    /// Seconds since 1970.
    pub at: u64,
    /// Which machine saw it.
    pub machine: String,
    #[serde(flatten)]
    pub fact: Fact,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Fact {
    /// Somebody has this address.
    Device { mac: Mac, ip: Ipv4Addr },
    /// What the device at this address calls itself.
    Name { ip: Ipv4Addr, source: Source, name: Words },
    /// A service that it announces, such as `_airplay._tcp`.
    Offers { ip: Ipv4Addr, service: Words },
    /// All doors that were open when we knocked. The others were closed.
    Doors { mac: Mac, open: Vec<Door> },
    /// What the router lets in from outside. `None` if it doesn't say.
    Forwards { list: Option<Vec<Forward>> },
    /// Programs on this machine that wait for somebody to call.
    Here { programs: Vec<Program> },
}

/// Where a name is from, the most telling one first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// It announces itself (mDNS).
    Announced,
    /// Its description for others (UPnP).
    Described,
    /// The title of its web page.
    Page,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Door {
    pub port: u16,
    /// How it greets.
    pub says: Option<Words>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Forward {
    pub outside: u16,
    pub to: Ipv4Addr,
    pub inside: u16,
    pub tcp: bool,
    /// Who asked for it, if the router says so.
    pub asked_by: Words,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Program {
    pub port: u16,
    pub name: Words,
    /// Anyone on the network can call it, and not only this machine.
    pub everyone: bool,
}

/// Words that a stranger chose, made harmless.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub struct Words(String);

impl Words {
    pub const MOST: usize = 80;

    pub fn new(text: &str) -> Words {
        let mut out = String::new();
        // Far more than fits, as most of it may be thrown away. But never all of a flood.
        for part in text.chars().take(Self::MOST * 50).map(|c| if is_harmless(c) { c } else { ' ' }).collect::<String>().split_whitespace() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(part);
        }
        if out.chars().count() > Self::MOST {
            out = out.chars().take(Self::MOST - 1).chain(['…']).collect();
        }
        Words(out)
    }

    pub fn bytes(text: &[u8]) -> Words {
        Words::new(&String::from_utf8_lossy(text.get(..Self::MOST * 200).unwrap_or(text)))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Nothing, if there is nothing to read.
    pub fn some(self) -> Option<Words> {
        self.0.chars().any(char::is_alphanumeric).then_some(self)
    }
}

/// Without what can't be seen, or what turns the direction of the text around, so that `gpj.exe` looks like `exe.jpg`.
fn is_harmless(c: char) -> bool {
    !(c.is_control()
        || matches!(c, '\u{ad}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{ffff}' | '\u{e0000}'..='\u{e0fff}')
        // Stacks of accents run over the lines above and below.
        || matches!(c, '\u{300}'..='\u{36f}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20ff}' | '\u{fe20}'..='\u{fe2f}'))
}

impl From<String> for Words {
    fn from(text: String) -> Words {
        Words::new(&text)
    }
}

impl From<Words> for String {
    fn from(words: Words) -> String {
        words.0
    }
}

impl fmt::Display for Words {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The hardware address of a device on the network.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Mac(pub [u8; 6]);

impl Mac {
    /// Whether it can belong to one device: not to nobody, and not to many at once.
    pub fn is_one_device(self) -> bool {
        self.0 != [0; 6] && self.0[0] & 1 == 0
    }

    /// Made up by the device, as phones do. Then it doesn't tell the maker.
    pub fn is_made_up(self) -> bool {
        self.0[0] & 2 != 0
    }
}

impl fmt::Display for Mac {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let [a, b, c, d, e, g] = self.0;
        write!(f, "{a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{g:02x}")
    }
}

impl FromStr for Mac {
    type Err = &'static str;

    /// As each system writes it: `a4:3e:51:0:1:2` on a Mac, `a4-3e-51-00-01-02` on Windows.
    fn from_str(text: &str) -> Result<Mac, Self::Err> {
        const WRONG: &str = "not a hardware address";
        let mut mac = [0; 6];
        let mut parts = text.split([':', '-']);
        for byte in &mut mac {
            let part = parts.next().filter(|part| matches!(part.len(), 1 | 2) && part.bytes().all(|b| b.is_ascii_hexdigit())).ok_or(WRONG)?;
            *byte = u8::from_str_radix(part, 16).map_err(|_| WRONG)?;
        }
        if parts.next().is_some() { Err(WRONG) } else { Ok(Mac(mac)) }
    }
}

impl TryFrom<String> for Mac {
    type Error = &'static str;
    fn try_from(text: String) -> Result<Mac, Self::Error> {
        text.parse()
    }
}

impl From<Mac> for String {
    fn from(mac: Mac) -> String {
        mac.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_of_strangers_are_harmless() {
        assert_eq!(Words::new("  Camera\r\n\x1b[31m in the\thall ").as_str(), "Camera [31m in the hall");
        assert_eq!(Words::new("photo\u{202e}gpj.exe").as_str(), "photo gpj.exe");
        assert_eq!(Words::new("Küche 📷 相机").as_str(), "Küche 📷 相机");
        assert_eq!(Words::new(&format!("a{}", "\u{301}".repeat(900))).as_str(), "a");
        let long = Words::new(&"x".repeat(10_000_000));
        assert_eq!(long.as_str().chars().count(), Words::MOST);
        assert!(long.as_str().ends_with('…'));
        assert_eq!(Words::bytes(&[0xff, 0xfe, 0, b'o', b'k']).as_str(), "ok");
        assert_eq!(Words::new(" - ").some(), None);
        // Also from a file or the console: there is no way around it.
        assert_eq!(serde_json::from_str::<Words>("\"a\\u202eb\"").unwrap().as_str(), "a b");
    }

    #[test]
    fn hardware_addresses_of_all_systems() {
        let mac = Mac([0xa4, 0x3e, 0x51, 0, 1, 2]);
        for text in ["a4:3e:51:0:1:2", "A4-3E-51-00-01-02", "a4:3e:51:00:01:02"] {
            assert_eq!(text.parse(), Ok(mac));
        }
        assert_eq!(mac.to_string(), "a4:3e:51:00:01:02");
        for text in ["", "a4:3e:51:0:1", "a4:3e:51:0:1:2:3", "a4:3e:51:0:1:+2", "a4:3e:51:0:1:222", "::::::", "dynamic"] {
            assert!(text.parse::<Mac>().is_err(), "{text}");
        }
        assert!(!Mac([0xff; 6]).is_one_device() && !Mac([0; 6]).is_one_device() && !Mac([1, 0, 0x5e, 0, 0, 1]).is_one_device());
        assert!(Mac([0x5e, 1, 2, 3, 4, 5]).is_made_up() && !mac.is_made_up());
    }

    #[test]
    fn events_survive_the_way_through_a_file() {
        let event = Event { format: FORMAT, at: 1, machine: "m".into(), fact: Fact::Doors { mac: Mac([2; 6]), open: vec![Door { port: 22, says: None }] } };
        let text = serde_json::to_string(&event).unwrap();
        assert_eq!(text, r#"{"format":1,"at":1,"machine":"m","kind":"doors","mac":"02:02:02:02:02:02","open":[{"port":22,"says":null}]}"#);
        assert_eq!(serde_json::from_str::<Event>(&text).unwrap(), event);
    }
}
