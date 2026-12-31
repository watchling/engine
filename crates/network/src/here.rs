//! Which programs on this computer wait for calls. The system knows, and we ask nobody else.

use event::{Program, Words};
use listeners::{Protocol, SocketState};
use std::collections::BTreeMap;

/// Without the rights of an administrator, some systems hide the programs of others.
pub fn programs() -> Option<Vec<Program>> {
    let mut all = BTreeMap::new();
    for found in listeners::get_all().ok()? {
        if found.protocol == Protocol::TCP && found.state == SocketState::Listen {
            let everyone = all.entry((found.socket.port(), Words::new(&found.process.name))).or_insert(false);
            *everyone |= !found.socket.ip().to_canonical().is_loopback();
        }
    }
    Some(all.into_iter().map(|((port, name), everyone)| Program { port, name, everyone }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn finds_ourselves() {
        let (all, own) = (TcpListener::bind("0.0.0.0:0").unwrap(), TcpListener::bind("127.0.0.1:0").unwrap());
        let programs = programs().unwrap();
        for (listener, everyone) in [(&all, true), (&own, false)] {
            let port = listener.local_addr().unwrap().port();
            assert_eq!(programs.iter().find(|p| p.port == port).map(|p| p.everyone), Some(everyone));
        }
    }
}
