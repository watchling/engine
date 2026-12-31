//! `watchling serve` watches. Everything else asks the one that watches.

mod list;
mod say;
mod service;

use link::{Answer, Ask, Level, Line, Page, Report};
use std::io::{IsTerminal, Write};
use std::process::ExitCode;
use std::{env, io};

const HELP: &str = "Watchling shows what is on your network, and what is open on this computer.

  watchling serve               watch, until you stop it
  watchling stop                stop watching
  watchling status              the one line that counts. Ends with 0 if all is fine, 1 if you should look, 3 if nobody watches
  watchling allow [no]          let it look around in the network that you are in now, or not
  watchling look                look around now
  watchling devices [--json]    every device on this network
  watchling doors               what your router lets in, and what is open on this computer
  watchling know ID [NAME]      I know this device, or this is fine
  watchling forget ID           I don't know it after all
";

fn say(text: &str) {
    let _ = writeln!(io::stdout(), "{text}");
}

pub fn complain(text: &str) {
    let _ = writeln!(io::stderr(), "{text}");
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match run(&args) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            complain(&e.to_string());
            ExitCode::from(2)
        }
    }
}

fn run(args: &[&str]) -> io::Result<u8> {
    let home = link::home()?;
    let ask = |ask| match link::ask(&home, ask) {
        Ok(Answer::No(why)) => Err(io::Error::other(why)),
        Ok(answer) => Ok(answer),
        Err(_) => Err(io::Error::other("Nobody is watching. Start it with: watchling serve")),
    };
    let report = || match ask(Ask::Report { since: None })? {
        Answer::Report(report) => Ok(*report),
        _ => Err(io::Error::other("The service gave a strange answer")),
    };
    match args {
        ["serve"] => service::run(&home)?,
        ["stop"] => {
            say(if link::stop(&link::home()?) { "Nobody is watching any more." } else { "It doesn't answer, and it doesn't end." });
        }
        ["status"] => {
            let report = match report() {
                Ok(report) => report,
                Err(why) => {
                    say(&why.to_string());
                    return Ok(3);
                }
            };
            say(&report.headline);
            return Ok(u8::from(report.level == Level::Look));
        }
        ["allow"] | ["allow", "no"] => {
            let network = report()?.network.ok_or_else(|| io::Error::other(say::NO_NETWORK))?;
            let yes = args.len() == 1;
            // Whoever types this should have read the question once.
            if let Some(question) = network.question.filter(|_| yes && io::stdin().is_terminal()) {
                show_page(&question);
                say("\nType yes to allow it:");
                let mut line = String::new();
                io::stdin().read_line(&mut line)?;
                if line.trim() != "yes" {
                    say("Nothing changed.");
                    return Ok(0);
                }
            }
            ask(Ask::Allow { network: network.id, yes })?;
            say(if yes { "Looking around. See: watchling devices" } else { "Watchling won't knock at the devices of this network." });
        }
        ["look"] => {
            ask(Ask::Look)?;
            say("Looking around. This takes up to a minute. See: watchling devices");
        }
        ["devices"] => show_devices(&report()?),
        ["devices", "--json"] => say(&serde_json::to_string_pretty(&report()?.devices)?),
        ["doors"] => {
            let report = report()?;
            for (title, lines) in [("What your router lets in", &report.inside), ("This computer", &report.here)] {
                say(title);
                lines.iter().for_each(show);
            }
        }
        ["know", id, name @ ..] => {
            let name = (!name.is_empty()).then(|| name.join(" "));
            ask(Ask::Know { id: (*id).into(), name })?;
        }
        ["forget", id] => {
            ask(Ask::Forget { id: (*id).into() })?;
        }
        _ => say(HELP.trim_end()),
    }
    Ok(0)
}

fn show(line: &Line) {
    let mark = if line.level == Level::Look { "!" } else { " " };
    say(&format!("  {mark} {}\n      {}", line.text, line.details));
    if let Some(id) = line.id.as_ref().filter(|_| line.level == Level::Look) {
        say(&format!("      If this is fine: watchling know '{id}'"));
    }
}

fn show_page(page: &Page) {
    say(&format!("\n{}\n{}\n", page.title, page.text));
    page.points.iter().chain(&page.never).for_each(|point| say(&format!("  · {point}")));
    if !page.note.is_empty() {
        say(&format!("\n{}", page.note));
    }
}

fn show_devices(report: &Report) {
    say(&report.headline);
    if let Some(network) = &report.network {
        say(&network.name);
        if let Some(page) = network.question.as_ref().or(network.hidden.as_ref()) {
            show_page(page);
            if network.question.is_some() || page.again {
                say("\n  watchling allow      yes");
            }
            say("  watchling allow no   no, only listen");
        }
    }
    for card in &report.devices {
        say(&format!("\n{}{}\n  {}\n  {} · {}", card.title, if card.known { "" } else { "  (new)" }, card.about, card.seen, card.details));
        card.lines.iter().for_each(show);
    }
}
