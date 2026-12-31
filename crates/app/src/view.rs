//! What is on the screen. The sentences come from the service, and only the labels of buttons are here.
//!
//! A screen reader only knows what has a role or is written with `text!`. The test at the end checks that nothing is missing.

use gpui::{AnyElement, Context, Div, Entity, FontWeight, Hsla, ListAlignment, ListState, Render, Role, SharedString, Stateful, Window, div, list, prelude::*, px, text};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::scroll::Scrollbar;
use gpui_component::tab::{Tab, TabBar};
use gpui_component::{ActiveTheme, Disableable};
use link::{Answer, Ask, Card, Level, Line, Report};
use std::io;
use std::path::PathBuf;
use std::time::Duration;

const OFTEN: Duration = Duration::from_secs(1);

const NOBODY: &str = "Nobody is watching";
const NOBODY_MORE: &str = "The part of Watchling that works in the background isn't running.";
const GOES_ON: &str = "Watchling goes on when you close this window.";
const STRANGE: &str = "This app and the background service don't fit together. Please update both.";
const TABS: [&str; 3] = ["Devices", "This computer", "From outside"];
const NOTHING: [&str; 3] = [
    "No devices yet. They show up here once Watchling has looked around.",
    "No program on this computer waits for calls.",
    "Watchling hasn't asked your router yet.",
];

enum Service {
    /// We haven't asked yet.
    Unknown,
    Away,
    Here(Box<Report>),
}

pub struct Main {
    home: PathBuf,
    service: Service,
    tab: usize,
    list: ListState,
    /// The device that is getting a name right now.
    naming: Option<String>,
    name: Entity<InputState>,
    /// Why something didn't work.
    problem: Option<SharedString>,
}

impl Main {
    pub fn new(home: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Main {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Its name, for example: Camera in the hall"));
        cx.subscribe(&name, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.save_name(cx);
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            while this.update(cx, |this, cx| this.refresh(cx)).is_ok() {
                cx.background_executor().timer(OFTEN).await;
            }
        })
        .detach();
        Main { home, service: Service::Unknown, tab: 0, list: ListState::new(0, ListAlignment::Top, px(600.)), naming: None, name, problem: None }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let since = if let Service::Here(report) = &self.service { Some(report.number) } else { None };
        let home = self.home.clone();
        let answer = cx.background_spawn(async move { link::ask(&home, Ask::Report { since }) });
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| this.hear(answer, cx));
        })
        .detach();
    }

    pub fn hear(&mut self, answer: io::Result<Answer>, cx: &mut Context<Self>) {
        match answer {
            Ok(Answer::Report(report)) => {
                // Stay where the person is reading, even if a device appears.
                let top = self.list.logical_scroll_top();
                self.list.splice(0..self.list.item_count(), report.devices.len());
                self.list.scroll_to(top);
                self.service = Service::Here(report);
            }
            Ok(Answer::Same | Answer::Done) => return,
            Ok(Answer::No(why)) => self.problem = Some(why.into()),
            Err(e) if e.kind() == io::ErrorKind::InvalidData => self.problem = Some(STRANGE.into()),
            Err(_) if matches!(self.service, Service::Away) => return,
            Err(_) => self.service = Service::Away,
        }
        cx.notify();
    }

    fn send(&mut self, ask: Ask, cx: &mut Context<Self>) {
        self.problem = None;
        let home = self.home.clone();
        let answer = cx.background_spawn(async move { link::ask(&home, ask) });
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                this.hear(answer, cx);
                this.refresh(cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        self.problem = crate::start_service().err().map(|e| format!("Couldn't start it: {e}").into());
        cx.notify();
    }

    /// "I know this one" also asks for a name, as "Camera in the hall" says more than a number.
    fn begin_name(&mut self, id: &str, title: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.naming = Some(id.into());
        let title = title.to_string();
        self.name.update(cx, |name, cx| {
            // Selected, so that typing replaces it.
            name.set_value(title, window, cx);
            name.select_all(window, cx);
            name.focus(window, cx);
        });
        self.list.remeasure();
        cx.notify();
    }

    fn save_name(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.naming.take() {
            let name = self.name.read(cx).value().to_string();
            self.list.remeasure();
            self.send(Ask::Know { id, name: Some(name) }, cx);
        }
    }

    fn top(&self, cx: &mut Context<Self>) -> Div {
        let (level, headline, looking) = match &self.service {
            Service::Unknown => (Level::Fine, "One moment…".to_string(), false),
            Service::Away => (Level::Look, NOBODY.to_string(), false),
            Service::Here(report) => (report.level, report.headline.clone(), report.looking),
        };
        // Never only a colour: the sentence says it, too.
        let sign = match (level, looking || matches!(self.service, Service::Unknown)) {
            (Level::Look, _) => "!",
            (Level::Fine, true) => "…",
            (Level::Fine, false) => "✓",
        };
        let network = if let Service::Here(report) = &self.service { report.network.clone() } else { None };
        // Whoever has answered can change their mind.
        let answered = network.clone().filter(|network| network.question.is_none());
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_4()
            .p_5()
            .child(div().size_10().flex_none().rounded_full().flex().items_center().justify_center().text_xl().font_weight(FontWeight::BOLD).border_2().border_color(colour(level, cx)).child(sign))
            .child(
                div()
                    .flex_1()
                    .min_w(px(240.))
                    .child(div().id("headline").role(Role::Heading).aria_level(1).aria_label(headline.clone()).text_xl().font_weight(FontWeight::SEMIBOLD).child(text!(headline)))
                    .children(network.map(|network| div().text_sm().text_color(cx.theme().muted_foreground).child(text!(network.name)))),
            )
            .children(answered.map(|network| {
                let yes = !network.allowed;
                let ask = Ask::Allow { network: network.id, yes };
                let change = Button::new("change").label(if yes { "Look around after all" } else { "Only listen" }).on_click(cx.listener(move |this, _, _, cx| this.send(ask.clone(), cx)));
                let label = if looking { "Looking around…" } else { "Look again" };
                div()
                    .flex()
                    .gap_2()
                    .when(!yes, |row| row.child(Button::new("look").label(label).loading(looking).disabled(looking).on_click(cx.listener(|this, _, _, cx| this.send(Ask::Look, cx)))))
                    .child(change)
            }))
    }

    /// What needs an answer before anything else.
    fn first(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let panel = |id: &'static str, words: &str| {
            div().id(id).role(Role::Group).aria_label(words.to_string()).mx_5().mb_4().p_4().rounded_lg().border_2().border_color(cx.theme().warning).flex().flex_col().gap_3().child(text!(words.to_string()))
        };
        match &self.service {
            Service::Unknown => None,
            Service::Away => Some(panel("away", NOBODY_MORE).child(div().flex().child(Button::new("start").primary().label("Start watching").on_click(cx.listener(|this, _, _, cx| this.start(cx)))))),
            Service::Here(report) => {
                let network = report.network.as_ref()?;
                let answer = |yes: bool| Ask::Allow { network: network.id.clone(), yes };
                let (yes, no) = (answer(true), answer(false));
                Some(
                    panel("question", network.question.as_ref()?).child(
                        div()
                            .flex()
                            .gap_3()
                            .child(Button::new("yes").primary().label("Yes, look around").on_click(cx.listener(move |this, _, _, cx| this.send(yes.clone(), cx))))
                            .child(Button::new("no").label("No, only listen").on_click(cx.listener(move |this, _, _, cx| this.send(no.clone(), cx)))),
                    ),
                )
            }
        }
    }

    fn device(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let Service::Here(report) = &self.service else { return div().into_any_element() };
        let Some(card) = report.devices.get(ix) else { return div().into_any_element() };
        let Card { id, title, about, details, known, own, present, lines } = card.clone();
        let naming = self.naming.as_ref() == Some(&id);
        let state = match (known, present) {
            (false, _) => Some("New"),
            (true, false) => Some("Away"),
            _ => None,
        };
        let muted = cx.theme().muted_foreground;
        let (for_name, for_forget, old) = (id.clone(), id.clone(), title.clone());
        let named = |word: &str| format!("{word}: {title}");
        let buttons = if naming {
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(div().flex_1().min_w(px(200.)).child(Input::new(&self.name).aria_label(named("Name"))))
                .child(Button::new(("save", ix)).primary().label("Save").on_click(cx.listener(|this, _, _, cx| this.save_name(cx))))
                .child(Button::new(("cancel", ix)).label("Cancel").on_click(cx.listener(|this, _, _, cx| {
                    this.naming = None;
                    this.list.remeasure();
                    cx.notify();
                })))
        } else {
            let label = if known { "Rename" } else { "I know this one" };
            div()
                .flex()
                .gap_2()
                .child(Button::new(("know", ix)).label(label).accessibility_label(named(label)).when(!known, |button| button.primary()).on_click(cx.listener(move |this, _, window, cx| this.begin_name(&for_name, &old, window, cx))))
                .when(known && !own, |row| {
                    let label = "I don't know it";
                    row.child(Button::new(("forget", ix)).ghost().label(label).accessibility_label(named(label)).on_click(cx.listener(move |this, _, _, cx| this.send(Ask::Forget { id: for_forget.clone() }, cx))))
                })
        };
        div()
            .px_5()
            .pb_3()
            .child(
                div()
                    .id(("device", ix))
                    .role(Role::ListItem)
                    .aria_label(state.map_or_else(|| title.clone(), |state| format!("{title}, {state}")))
                    .aria_position_in_set(ix + 1)
                    .aria_size_of_set(report.devices.len())
                    .p_4()
                    .rounded_lg()
                    .border_1()
                    .border_color(if known { cx.theme().border } else { cx.theme().warning })
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().min_w_0().font_weight(FontWeight::SEMIBOLD).child(text!(title.clone())))
                            .children(state.map(|state| div().flex_none().px_2().rounded_full().text_xs().border_1().border_color(if known { cx.theme().border } else { cx.theme().warning }).child(text!(state)))),
                    )
                    .child(div().child(text!(about)))
                    .child(div().text_sm().text_color(muted).child(text!(details)))
                    .children(lines.into_iter().enumerate().map(|(n, line)| self.line(n, line, cx)))
                    .child(buttons),
            )
            .into_any_element()
    }

    fn line(&self, n: usize, line: Line, cx: &mut Context<Self>) -> Stateful<Div> {
        let Line { id, level, text, details } = line;
        let look = level == Level::Look;
        let spoken = if look { format!("Look at this: {text}") } else { text.clone() };
        div()
            .id(("line", n))
            .role(Role::Group)
            .aria_label(spoken)
            .flex()
            .gap_3()
            .child(div().flex_none().w_4().text_center().font_weight(FontWeight::BOLD).child(if look { "!" } else { "·" }))
            .child(div().flex_1().min_w_0().child(text!(text.clone())).child(div().text_sm().text_color(cx.theme().muted_foreground).child(text!(details))))
            .children(id.map(|id| {
                let (label, ask) = if look { ("This is fine", Ask::Know { id, name: None }) } else { ("Not fine", Ask::Forget { id }) };
                div().flex_none().child(Button::new(("fine", n)).label(label).accessibility_label(format!("{label}: {text}")).on_click(cx.listener(move |this, _, _, cx| this.send(ask.clone(), cx))))
            }))
    }

    fn body(&self, cx: &mut Context<Self>) -> AnyElement {
        let Service::Here(report) = &self.service else { return div().into_any_element() };
        let empty = |tab: usize| div().px_5().text_color(cx.theme().muted_foreground).children(NOTHING.get(tab).map(|words| text!(*words))).into_any_element();
        if self.tab == 0 {
            if report.devices.is_empty() {
                return empty(0);
            }
            return div()
                .id("devices")
                .role(Role::List)
                .aria_label("Devices on this network")
                .relative()
                .size_full()
                .child(list(self.list.clone(), cx.processor(|this, ix, _, cx| this.device(ix, cx))).size_full())
                .child(div().absolute().top_0().right_0().bottom_0().w(px(14.)).child(Scrollbar::vertical(&self.list)))
                .into_any_element();
        }
        let lines = if self.tab == 1 { &report.here } else { &report.inside };
        if lines.is_empty() {
            return empty(self.tab);
        }
        let lines: Vec<_> = lines.clone().into_iter().enumerate().map(|(n, line)| self.line(n, line, cx)).collect();
        div().id(("lines", self.tab)).role(Role::List).size_full().overflow_y_scroll().px_5().pb_5().flex().flex_col().gap_4().children(lines).into_any_element()
    }
}

fn colour(level: Level, cx: &Context<Main>) -> Hsla {
    if level == Level::Look { cx.theme().warning } else { cx.theme().success }
}

impl Render for Main {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let here = matches!(self.service, Service::Here(_));
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.top(cx))
            .children(self.problem.clone().map(|problem| div().id("problem").role(Role::Alert).aria_label(problem.clone()).mx_5().mb_4().p_3().rounded_lg().border_1().border_color(cx.theme().danger).child(text!(problem))))
            .children(self.first(cx))
            .when(here, |main| {
                main.child(div().px_5().pb_4().child(TabBar::new("places").selected_index(self.tab).children(TABS.map(|label| Tab::new().label(label))).on_click(cx.listener(|this, tab: &usize, _, cx| {
                    this.tab = *tab;
                    cx.notify();
                }))))
                .child(div().flex_1().min_h_0().child(self.body(cx)))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .px_5()
                        .py_2()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .child(div().text_sm().text_color(cx.theme().muted_foreground).child(text!(GOES_ON)))
                        .child(Button::new("stop").ghost().label("Stop watching").on_click(cx.listener(|this, _, _, cx| this.send(Ask::Stop, cx)))),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{KeyUpEvent, Keystroke, TestAppContext, VisualTestContext, size};
    use link::{Network, Server};
    use serde_json::Value;
    use std::sync::{Arc, Mutex};
    use std::{env, fs, process, thread};

    fn line(id: Option<&str>, level: Level, text: &str) -> Line {
        Line { id: id.map(Into::into), level, text: text.into(), details: format!("Details of {text}") }
    }

    fn report(allowed: bool, number: u64) -> Report {
        let card = |id: &str, title: &str, known, present| Card {
            id: id.into(),
            title: title.into(),
            about: format!("About {title}"),
            details: format!("Address of {title}"),
            known,
            own: id == "b",
            present,
            lines: vec![line(None, Level::Look, &format!("Door of {title}"))],
        };
        Report {
            number,
            level: Level::Look,
            headline: "Look at this: one device".into(),
            network: Some(Network { id: "home".into(), name: "192.168.1.0/24".into(), question: (!allowed).then(|| "May Watchling look around?".into()), allowed }),
            looking: false,
            devices: if allowed { vec![card("a", "Camera", false, true), card("b", "Printer", true, false)] } else { Vec::new() },
            inside: vec![line(Some("forward"), Level::Look, "The Internet can reach the camera")],
            here: vec![line(Some("here"), Level::Fine, "postgres answers")],
        }
    }

    /// What a screen reader gets: all the words, and the name of what has the focus.
    fn heard(cx: &mut VisualTestContext) -> (Vec<String>, String) {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let json = cx.update(|window, _| window.debug_a11y_tree_json()).unwrap();
        let tree: Value = serde_json::from_str(&json).unwrap();
        let words = |node: &Value| node["aria"]["label"].as_str().or(node["aria"]["value"].as_str()).unwrap_or_default().to_string();
        let focus = tree["gpui_focus"].as_str().map(|id| words(&tree["nodes"][id])).unwrap_or_default();
        (tree["nodes"].as_object().unwrap().values().map(words).collect(), focus)
    }

    fn hears(cx: &mut VisualTestContext, wanted: &[&str]) {
        let (all, _) = heard(cx);
        for words in wanted {
            assert!(all.iter().any(|heard| heard == words), "{words:?} is missing in {all:?}");
        }
    }

    /// Without a mouse: Tab until it has the focus.
    fn go_to(cx: &mut VisualTestContext, name: &str) {
        let mut met = Vec::new();
        for _ in 0..20 {
            let (_, focus) = heard(cx);
            if focus == name {
                return;
            }
            met.push(focus);
            cx.simulate_keystrokes("tab");
        }
        panic!("the keyboard doesn't reach {name:?}, only {met:?}");
    }

    /// Down and up again, as a button only counts when somebody lets go.
    fn enter(cx: &mut VisualTestContext) {
        cx.simulate_keystrokes("enter");
        cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse("enter").unwrap() });
    }

    fn press(cx: &mut VisualTestContext, name: &str) {
        go_to(cx, name);
        enter(cx);
    }

    #[gpui::test]
    fn the_whole_app_with_a_screen_reader_and_a_keyboard(cx: &mut TestAppContext) {
        let home = env::temp_dir().join(format!("wl-app-{}", process::id()));
        fs::create_dir_all(&home).unwrap();
        cx.update(gpui_component::init);
        let its = home.clone();
        let (view, cx) = cx.add_window_view(|window, cx| {
            let main = cx.new(|cx| Main::new(its, window, cx));
            gpui_component::Root::new(main, window, cx)
        });
        let _ = view;
        cx.simulate_resize(size(px(780.), px(900.)));
        cx.simulate_accessibility_activation();
        hears(cx, &[NOBODY, NOBODY_MORE, "Start watching"]);

        // Now the service comes up.
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (server, list) = (Server::new(&home).unwrap(), asked.clone());
        thread::spawn(move || {
            server.run(move |ask| {
                let mut asked = list.lock().unwrap();
                let allowed = asked.iter().any(|ask| matches!(ask, Ask::Allow { yes: true, .. }));
                let number = 1 + u64::from(allowed);
                match ask {
                    Ask::Report { since } if since == Some(number) => Answer::Same,
                    Ask::Report { .. } => Answer::Report(Box::new(report(allowed, number))),
                    Ask::Look => Answer::No("Not now".into()),
                    other => {
                        asked.push(other);
                        Answer::Done
                    }
                }
            });
        });
        cx.executor().advance_clock(OFTEN);
        hears(cx, &["Look at this: one device", "192.168.1.0/24", "May Watchling look around?", "No, only listen", NOTHING[0]]);
        press(cx, "Yes, look around");

        hears(cx, &["Camera, New", "About Camera", "Address of Camera", "Look at this: Door of Camera", "Details of Door of Camera", "Printer, Away", "Rename: Printer", "Only listen"]);
        assert!(!heard(cx).0.contains(&"I don't know it: Printer".into()), "nobody can forget their own computer");
        press(cx, "I know this one: Camera");
        assert_eq!(heard(cx).1, "Name: Camera", "one can type right away");
        cx.simulate_input("Hall");
        enter(cx);
        press(cx, "Look again");
        hears(cx, &["Not now"]);

        go_to(cx, "Devices");
        cx.simulate_keystrokes("right");
        enter(cx);
        hears(cx, &["postgres answers", "Not fine: postgres answers"]);
        go_to(cx, "This computer");
        cx.simulate_keystrokes("right");
        enter(cx);
        hears(cx, &["Look at this: The Internet can reach the camera"]);
        press(cx, "This is fine: The Internet can reach the camera");
        hears(cx, &[GOES_ON]);
        press(cx, "Stop watching");
        cx.run_until_parked();

        let know = |id: &str, name: Option<&str>| Ask::Know { id: id.into(), name: name.map(Into::into) };
        assert_eq!(*asked.lock().unwrap(), [Ask::Allow { network: "home".into(), yes: true }, know("a", Some("Hall")), know("forward", None), Ask::Stop]);
        fs::remove_dir_all(home).unwrap();
    }
}
