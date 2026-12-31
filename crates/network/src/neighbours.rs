//! The list that every computer keeps of the devices next to it, with their hardware addresses.

use crate::{Network, pause};
use event::Mac;
use std::collections::BTreeMap;
use std::net::{Ipv4Addr, UdpSocket};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// A word to each address. What we say doesn't matter: before it can send, our system has to ask who has the address,
/// and even a device that ignores us answers that.
pub fn knock(network: &Network, stop: &AtomicBool) {
    if network.is_too_large() {
        return;
    }
    let Ok(socket) = UdpSocket::bind((network.ip, 0)) else { return };
    // Twice, as devices that save power often miss the first one.
    for _ in 0..2 {
        for ip in network.addresses() {
            // Port 9 is there to be ignored (RFC 863).
            let _ = socket.send_to(&[], (ip, 9));
            pause(Duration::from_millis(4), stop);
        }
        pause(Duration::from_secs(1), stop);
    }
}

/// Reads the list. Sends nothing.
pub fn neighbours(network: &Network) -> Vec<(Ipv4Addr, Mac)> {
    let mut all = read(&table(), network);
    all.extend(network.mac.map(|mac| (network.ip, mac)));
    all.into_iter().collect()
}

fn table() -> String {
    if cfg!(target_os = "linux") {
        return std::fs::read_to_string("/proc/net/arp").unwrap_or_default();
    }
    // With the whole path, so that nobody can slip in another program of that name.
    let mut command = if cfg!(windows) { Command::new(r"C:\Windows\System32\arp.exe") } else { Command::new("/usr/sbin/arp") };
    let done = command.arg(if cfg!(windows) { "-a" } else { "-an" }).output();
    done.map(|done| String::from_utf8_lossy(&done.stdout).into_owned()).unwrap_or_default()
}

/// Each system writes its list in another way, and Windows in the language of the user. But an address looks the same everywhere.
fn read(table: &str, network: &Network) -> BTreeMap<Ipv4Addr, Mac> {
    let of = |line: &str| {
        let ip = line.split_whitespace().find_map(|word| word.trim_matches(['(', ')']).parse::<Ipv4Addr>().ok())?;
        let mac = line.split_whitespace().find_map(|word| word.parse::<Mac>().ok())?;
        (network.has(ip) && ip != network.ip && mac.is_one_device()).then_some((ip, mac))
    };
    table.lines().filter_map(of).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUTER: Mac = Mac([0xa4, 0x3e, 0x51, 0, 1, 2]);

    #[test]
    fn the_lists_of_all_three_systems() {
        let mac = "? (192.168.1.1) at a4:3e:51:0:1:2 on en0 ifscope [ethernet]\n? (192.168.1.7) at (incomplete) on en0 ifscope [ethernet]\n? (192.168.1.255) at ff:ff:ff:ff:ff:ff on en0 ifscope [ethernet]\n? (224.0.0.251) at 1:0:5e:0:0:fb on en0 ifscope permanent [ethernet]\n";
        let linux = "IP address       HW type     Flags       HW address            Mask     Device\n192.168.1.1      0x1         0x2         a4:3e:51:00:01:02     *        eth0\n192.168.1.7      0x1         0x0         00:00:00:00:00:00     *        eth0\n172.17.0.2       0x1         0x2         02:42:ac:11:00:02     *        docker0\n";
        let windows = "\r\nSchnittstelle: 192.168.1.12 --- 0x5\r\n  Internetadresse       Physische Adresse     Typ\r\n  192.168.1.1           a4-3e-51-00-01-02     dynamisch \r\n  192.168.1.255         ff-ff-ff-ff-ff-ff     statisch  \r\n";
        for table in [mac, linux, windows] {
            assert_eq!(read(table, &crate::home()), BTreeMap::from([(Ipv4Addr::new(192, 168, 1, 1), ROUTER)]), "{table}");
        }
        assert_eq!(read("garbage 999.1.1.1 zz:zz\n\n192.168.1.4\na4:3e:51:0:1:2", &crate::home()), BTreeMap::new());
    }
}
