//! What is on the screen. The sentences come from the service, and only the labels of buttons are here.
//!
//! A screen reader only knows what has a role or is written with `say` or `heading`. The test at the end checks that nothing is missing.

use crate::look::{self, Colours, Icon, Mood, button, colours, heading, icon, owl, say, size, small_button, steps, tile, title};
use gpui::{AnyElement, Context, Div, Entity, FocusHandle, FontWeight, Hsla, ListAlignment, ListState, Pixels, Render, Role, ScrollHandle, SharedString, Stateful, Window, div, list, prelude::*, px, relative};
use gpui_component::Disableable;
use gpui_component::button::{Button, ButtonRounded, ButtonVariants};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::scroll::Scrollbar;
use link::{Answer, Ask, Card, Kind, Level, Line, Page, Report, Todo, What};
use std::collections::BTreeMap;
use std::io;
use std::net::{Ipv6Addr, SocketAddrV6, UdpSocket};
use std::path::PathBuf;
use std::time::Duration;

const OFTEN: Duration = Duration::from_secs(1);
/// Below that, the places move from the side to the top.
const NARROW: Pixels = px(760.);
const MOST_CHANGES: usize = 6;
/// Interfaces of the system have numbers, and Wi-Fi is one of the first.
const MOST_INTERFACES: u32 = 32;
const NOBODY_THERE: Ipv6Addr = Ipv6Addr::new(0xfe80, 0, 0, 0, 0x5761, 0x7463, 0x686c, 0x696e);

const MOMENT: &str = "One moment…";
const NOBODY: &str = "Nobody is watching";
const NOBODY_MORE: &str = "The part of Watchling that works in the background isn't running.";
const OLD: &str = "Watchling has been updated";
const OLD_MORE: &str = "The part that works in the background is still another version. Start it again, and both fit together.";
const WATCHING: &str = "Watching your network";
const GOES_ON: &str = "It goes on when you close this window.";
const PLACES: [&str; 4] = ["Overview", "Devices", "This computer", "From outside"];
const COMPUTER_MORE: &str = "Programs that wait for calls. Most of them only answer to this computer itself.";
const OUTSIDE_MORE: &str = "What your router lets in from the Internet.";
const NOTHING: [&str; 3] = [
    "No devices yet. They show up here once Watchling has looked around.",
    "No program on this computer waits for calls.",
    "Watchling hasn't asked your router yet.",
];
/// We know of no address for the page about the local network. If macOS doesn't know this one, it opens Privacy & Security, and that is one click away.
const SETTINGS: &str = "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_LocalNetwork";

enum Service {
    /// We haven't asked yet.
    Unknown,
    Away,
    /// It is another version, and we don't understand each other.
    Old,
    Here(Box<Report>),
}

#[derive(Clone, Debug, PartialEq)]
enum Place {
    Overview,
    Devices,
    Computer,
    Outside,
    Device(String),
}

pub struct Main {
    home: PathBuf,
    service: Service,
    place: Place,
    /// Where "back" leads.
    back: Place,
    list: ListState,
    scroll: ScrollHandle,
    /// The heading of the page.
    top: FocusHandle,
    /// The device that is getting a name right now.
    naming: Option<String>,
    name: Entity<InputState>,
    /// Somebody wants to know exactly.
    details: bool,
    /// We are starting the service.
    starting: bool,
    /// Why something didn't work.
    problem: Option<SharedString>,
}

impl Main {
    pub fn new(home: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Main {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Its name, for example: Camera in the hall"));
        cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.save_name(window, cx);
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            while this.update(cx, |this, cx| this.refresh(cx)).is_ok() {
                cx.background_executor().timer(OFTEN).await;
            }
        })
        .detach();
        Main {
            home,
            service: Service::Unknown,
            place: Place::Overview,
            back: Place::Overview,
            list: ListState::new(0, ListAlignment::Top, px(600.)),
            scroll: ScrollHandle::new(),
            top: cx.focus_handle(),
            naming: None,
            name,
            details: false,
            starting: false,
            problem: None,
        }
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

    /// For pictures and tests: this answer, on this page, without a service.
    #[allow(dead_code)]
    pub fn show(&mut self, answer: Option<Answer>, place: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.hear(answer.ok_or_else(|| io::ErrorKind::NotFound.into()), cx);
        let place = match place {
            "" => return,
            "overview" => Place::Overview,
            "devices" => Place::Devices,
            "computer" => Place::Computer,
            "outside" => Place::Outside,
            id => Place::Device(id.into()),
        };
        self.go(place, window, cx);
    }

    /// The answer to "what is there to show?"
    fn hear(&mut self, answer: io::Result<Answer>, cx: &mut Context<Self>) {
        match answer {
            Ok(Answer::Report(report)) => {
                // Stay where the person is reading, even if a device appears.
                let top = self.list.logical_scroll_top();
                self.list.splice(0..self.list.item_count(), report.devices.len());
                self.list.scroll_to(top);
                if matches!(&self.place, Place::Device(id) if !report.devices.iter().any(|card| card.id == *id)) {
                    self.place = Place::Devices;
                }
                self.service = Service::Here(report);
            }
            Ok(Answer::Same | Answer::Done) => return,
            Ok(Answer::No(_)) => self.service = Service::Old,
            Err(e) if e.kind() == io::ErrorKind::InvalidData => self.service = Service::Old,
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
                if let Ok(Answer::No(why)) = answer {
                    this.problem = Some(why.into());
                    cx.notify();
                }
                this.refresh(cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// The button that somebody pressed goes away with this. So the keyboard goes on at the heading, which tells what is left.
    fn settle(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        self.top.focus(window, cx);
        self.send(ask, cx);
    }

    /// If there is one that doesn't fit, it ends first.
    fn start(&mut self, cx: &mut Context<Self>) {
        (self.starting, self.problem) = (true, None);
        let home = self.home.clone();
        let done = cx.background_spawn(async move { if link::stop(&home) { crate::start_service() } else { Err(io::Error::other("the old one doesn't end")) } });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                this.starting = false;
                this.problem = done.err().map(|e| format!("Couldn't start it: {e}").into());
                this.refresh(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn go(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.place, Place::Device(_)) {
            self.back = self.place.clone();
        }
        self.place = place;
        (self.naming, self.details, self.problem) = (None, false, None);
        self.scroll = ScrollHandle::new();
        self.top.focus(window, cx);
        cx.notify();
    }

    /// "I know it" also asks for a name, as "Camera in the hall" says more than a number.
    fn begin_name(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Service::Here(report) = &self.service else { return };
        let old = report.devices.iter().find(|card| card.id == id).map(|card| card.title.clone()).unwrap_or_default();
        self.naming = Some(id.into());
        self.name.update(cx, |name, cx| {
            // Selected, so that typing replaces it.
            name.set_value(old, window, cx);
            name.select_all(window, cx);
            name.focus(window, cx);
        });
        self.list.remeasure();
        cx.notify();
    }

    fn save_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.naming.take() {
            let name = self.name.read(cx).value().to_string();
            self.list.remeasure();
            self.settle(Ask::Know { id, name: Some(name) }, window, cx);
        }
    }

    // Buttons that show up in several places.

    fn name_form(&self, title: &str, cx: &mut Context<Self>) -> Div {
        div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(div().flex_grow_1().flex_basis(px(260.)).child(Input::new(&self.name).h(size(44.)).aria_label(format!("Name: {title}"))))
            .child(button("save", "Save").primary().on_click(cx.listener(|this, _, window, cx| this.save_name(window, cx))))
            .child(button("cancel", "Cancel").on_click(cx.listener(|this, _, window, cx| {
                this.naming = None;
                this.list.remeasure();
                this.top.focus(window, cx);
                cx.notify();
            })))
    }

    fn know_button(&self, id: &str, title: &str, cx: &mut Context<Self>) -> Button {
        let its = id.to_string();
        button(name_of("know", id), "I know it").accessibility_label(format!("I know it: {title}")).on_click(cx.listener(move |this, _, window, cx| this.begin_name(&its, window, cx)))
    }

    fn fine_button(&self, todo: &Todo, cx: &mut Context<Self>) -> Button {
        let label = if todo.what == What::Forward { "I want this" } else { "This is fine" };
        let ask = Ask::Know { id: todo.id.clone(), name: None };
        button(name_of("fine", &todo.id), label).accessibility_label(format!("{label}: {}", todo.title)).on_click(cx.listener(move |this, _, window, cx| this.settle(ask.clone(), window, cx)))
    }

    fn look_button(&self, id: &str, looking: bool, sign: Option<AnyElement>, label: &'static str, cx: &mut Context<Self>) -> Button {
        look::button_with(name_of("look", id), sign, if looking { "Looking around…" } else { label }).disabled(looking).on_click(cx.listener(|this, _, _, cx| this.send(Ask::Look, cx)))
    }

    fn allow(&self, button: Button, network: &str, yes: bool, cx: &mut Context<Self>) -> Button {
        let ask = Ask::Allow { network: network.into(), yes };
        button.on_click(cx.listener(move |this, _, window, cx| {
            if yes {
                make_the_mac_ask();
            }
            this.settle(ask.clone(), window, cx);
        }))
    }

    fn trouble(&self, c: Colours) -> Option<Stateful<Div>> {
        let problem = self.problem.clone()?;
        Some(div().id("problem").role(Role::Alert).aria_label(problem.clone()).flex().items_center().gap_3().px_4().py_3().rounded_lg().border_1().border_color(c.look_text).child(icon(Icon::Alert, 20., c.look_text)).child(div().flex_1().min_w_0().child(problem)))
    }

    // Pages that fill the whole window, as nothing else can go on before them.

    fn whole(&self, narrow: bool, back: Hsla, art: Div, inner: Div) -> Div {
        let side = div().flex_none().overflow_hidden().bg(back).flex().justify_center().items_end().child(art);
        let inner = inner.flex_none().w_full().max_w(px(740.)).my_auto().p(px(if narrow { 24. } else { 48. })).flex().flex_col().gap(size(22.));
        div()
            .size_full()
            .flex()
            .when(narrow, |page| page.flex_col())
            .child(if narrow { side.w_full().h(px(140.)) } else { side.w(relative(0.38)).h_full() })
            .child(div().id("page").flex_1().min_w_0().min_h_0().overflow_y_scroll().track_scroll(&self.scroll).flex().flex_col().child(inner))
    }

    fn words(&self, words: &str, more: &str) -> Div {
        div().flex().flex_col().gap_3().child(title(36., words.to_string(), &self.top)).when(!more.is_empty(), |all| all.child(div().text_size(size(18.)).child(say(more.to_string()))))
    }

    fn nobody(&self, narrow: bool, c: Colours, cx: &mut Context<Self>) -> Div {
        let art = div().mb(px(-60.)).child(owl(if narrow { 180. } else { 360. }, Mood::Asleep, c));
        let (words, more, label) = match &self.service {
            Service::Old => (OLD, OLD_MORE, "Start it again"),
            Service::Away => (NOBODY, NOBODY_MORE, "Start watching"),
            _ => (MOMENT, "", ""),
        };
        let start = button("start", if self.starting { MOMENT } else { label }).primary().disabled(self.starting).on_click(cx.listener(|this, _, _, cx| this.start(cx)));
        self.whole(narrow, c.chip, art, div().child(self.words(words, more)).children(self.trouble(c)).when(!label.is_empty(), |all| all.child(div().flex().child(start))))
    }

    /// The first question, or what to do if the system hides the network after the yes.
    fn page(&self, page: &Page, network: &link::Network, narrow: bool, c: Colours, cx: &mut Context<Self>) -> Div {
        let asks = network.question.is_some();
        let point = |n: usize, sign: Icon, words: &String| div().id(("point", n)).role(Role::ListItem).flex().gap_3().child(icon(sign, 24., c.ink)).child(div().flex_1().min_w_0().child(say(words.clone())));
        let points = if asks {
            let all = page.points.iter().map(|words| (Icon::Check, words)).chain(page.never.iter().map(|words| (Icon::Never, words)));
            div().flex().flex_col().gap_3().children(all.enumerate().map(|(n, (sign, words))| point(n, sign, words)))
        } else {
            steps(&page.points, c)
        };
        let buttons = div().flex().flex_wrap().gap_2();
        let buttons = if asks {
            buttons.child(self.allow(button("yes", "Yes, look around").primary(), &network.id, true, cx)).child(self.allow(button("no", "No, only listen"), &network.id, false, cx))
        } else {
            buttons
                .when(page.settings, |row| row.child(button("settings", "Open the settings").primary().on_click(|_, _, cx| cx.open_url(SETTINGS))))
                .when(page.again, |row| row.child(self.allow(button("again", if page.waiting { MOMENT } else { "Try again" }), &network.id, true, cx).disabled(page.waiting)))
                .child(self.allow(button("no", "Only listen").map(|no| if page.again { no.ghost() } else { no.primary() }), &network.id, false, cx))
        };
        let which = if self.details { network.name.clone() } else { "Which network is this?".into() };
        let note = div()
            .pt_4()
            .border_t_1()
            .border_color(c.line)
            .text_color(c.muted)
            .flex()
            .flex_col()
            .items_start()
            .gap_1()
            .when(!page.note.is_empty(), |all| all.child(say(page.note.clone())))
            .child(if self.details {
                div().text_color(c.ink).child(say(which)).into_any_element()
            } else {
                small_button("which", which)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.details = true;
                        cx.notify();
                    }))
                    .into_any_element()
            });
        let art = if page.settings && !narrow {
            switch(c)
        } else {
            let mood = if asks { Mood::Fine } else { Mood::Look };
            div().mb(px(if narrow { -50. } else { -70. })).child(owl(if narrow { 190. } else { 400. }, mood, c))
        };
        let inner = div().child(self.words(&page.title, &page.text)).children(self.trouble(c)).child(points).child(buttons).child(note);
        self.whole(narrow, if asks { c.fine } else { c.look }, art, inner)
    }

    // The places.

    fn side(&self, report: &Report, narrow: bool, c: Colours, cx: &mut Context<Self>) -> Div {
        let count = |what: What| report.todo.iter().filter(|todo| todo.what == what).count();
        let here = if matches!(self.place, Place::Device(_)) { &Place::Devices } else { &self.place };
        let places = [
            (Place::Overview, Icon::Overview, report.todo.len(), true),
            (Place::Devices, Icon::Phone, report.devices.len(), false),
            (Place::Computer, Icon::Computer, count(What::Program), true),
            (Place::Outside, Icon::Outside, count(What::Forward), true),
        ];
        let places = places.into_iter().zip(PLACES).enumerate().map(|(n, ((place, sign, count, hot), label))| {
            let on = place == *here;
            let spoken = if count == 0 { label.to_string() } else if hot { format!("{label}, {count} to look at") } else { format!("{label}, {count}") };
            let number = div().flex_none().ml_auto().min_w(size(26.)).px_2().rounded_full().text_center().text_size(size(14.)).font_weight(FontWeight::SEMIBOLD).map(|all| if hot { all.bg(c.look) } else { all.text_color(c.muted) }).child(count.to_string());
            Button::new(("place", n))
                .ghost()
                .accessibility_label(spoken)
                .aria_selected(on)
                .h(size(44.))
                .px_3()
                .rounded(ButtonRounded::Size(px(10.)))
                .when(on, |button| button.bg(c.card))
                .when(!narrow, |button| button.w_full())
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap_3()
                        .text_size(size(16.))
                        .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                        .child(icon(sign, 21., c.ink))
                        .child(label)
                        .when(count > 0, |row| row.child(number)),
                )
                .on_click(cx.listener(move |this, _, window, cx| this.go(place.clone(), window, cx)))
        });
        let places = div().id("places").role(Role::Navigation).aria_label("Places").flex().gap_1().map(|all| if narrow { all.flex_wrap() } else { all.flex_col() }).children(places);
        let network = report.network.as_ref();
        let more = div()
            .flex()
            .flex_wrap()
            .gap_x_4()
            .children(network.map(|network| {
                let yes = !network.allowed;
                self.allow(small_button("change", if yes { "Look around after all" } else { "Only listen" }), &network.id, yes, cx)
            }))
            .child(small_button("stop", "Stop watching").on_click(cx.listener(|this, _, _, cx| this.send(Ask::Stop, cx))));
        let foot = div().text_size(size(14.)).text_color(c.muted).flex().flex_col().gap_1().when(!narrow, |foot| foot.mt_auto().px_3().child(div().font_weight(FontWeight::SEMIBOLD).text_color(c.ink).child(say(WATCHING))).child(say(GOES_ON))).child(more);
        let logo = div().flex().items_center().gap_2().px_2().child(owl(30., Mood::Fine, c)).child(div().text_size(size(19.)).font_weight(FontWeight::BOLD).child("Watchling"));
        div().flex_none().bg(c.side).flex().flex_col().map(|side| if narrow { side.w_full().px_3().py_2().gap_1() } else { side.w(px(232.)).h_full().px(px(14.)).py_5().gap(px(22.)).child(logo) }).child(places).child(foot)
    }

    fn band(&self, report: &Report, narrow: bool, c: Colours, cx: &mut Context<Self>) -> Div {
        let (mood, back) = if report.level == Level::Look { (Mood::Look, c.look) } else { (Mood::Fine, c.fine) };
        let network = report.network.as_ref();
        let act = network.map(|network| if network.allowed { self.look_button("band", report.looking, Some(icon(Icon::Again, 19., c.ink).into_any_element()), "Look again", cx) } else { self.allow(button("after all", "Look around after all").primary(), &network.id, true, cx) });
        let words = div().flex_grow_1().flex_basis(px(260.)).min_w_0().flex().flex_col().gap_2().child(title(if narrow { 30. } else { 40. }, report.headline.clone(), &self.top)).when(!report.more.is_empty(), |all| all.child(div().text_size(size(18.)).child(say(report.more.clone()))));
        div()
            .flex_none()
            .overflow_hidden()
            .bg(back)
            .flex()
            .items_end()
            .gap(px(if narrow { 16. } else { 26. }))
            .px(px(if narrow { 20. } else { 36. }))
            .pt(px(if narrow { 20. } else { 30. }))
            .child(div().flex_none().mb(px(-22.)).child(owl(if narrow { 84. } else { 140. }, mood, c)))
            .child(div().flex_1().min_w_0().pb(px(if narrow { 20. } else { 30. })).flex().flex_wrap().items_end().gap_3().child(words).children(act))
    }

    fn todo(&self, n: usize, todo: &Todo, of: usize, c: Colours, cx: &mut Context<Self>) -> Stateful<Div> {
        let naming = self.naming.as_ref() == Some(&todo.id);
        let sign = if todo.what == What::Many { Icon::Phone } else { Icon::of(todo.kind) };
        let go = |label: &'static str, place: Place, cx: &mut Context<Self>| button(name_of("how", &todo.id), label).accessibility_label(format!("{label}: {}", todo.title)).on_click(cx.listener(move |this, _, window, cx| this.go(place.clone(), window, cx)));
        let device = || todo.device.clone().map_or(Place::Devices, Place::Device);
        let buttons = div().flex_none().flex().flex_wrap().gap_2();
        let buttons = match todo.what {
            What::New => buttons.child(self.know_button(&todo.id, &todo.title, cx).primary()).child(go("I don't know it", device(), cx)),
            What::Many => buttons.child(go("Go through them", Place::Devices, cx).primary()),
            What::Door => buttons.child(go("How to fix it", device(), cx).primary()).child(self.fine_button(todo, cx)),
            What::Program => buttons.child(go("How to fix it", Place::Computer, cx).primary()).child(self.fine_button(todo, cx)),
            What::Forward => buttons.child(go("How to close it", Place::Outside, cx).primary()).child(self.fine_button(todo, cx)),
        };
        let words = div().flex_grow_1().flex_basis(px(280.)).min_w_0().child(heading(2, 18., todo.title.clone())).child(div().mt_1().text_color(c.muted).child(say(todo.text.clone())));
        div()
            .id(("todo", n))
            .role(Role::ListItem)
            .aria_position_in_set(n + 1)
            .aria_size_of_set(of)
            .py(px(18.))
            .when(n > 0, |row| row.border_t_1().border_color(c.line))
            .flex()
            .flex_wrap()
            .items_center()
            .gap_4()
            .child(div().flex_grow_1().flex_basis(px(360.)).min_w_0().flex().items_center().gap(px(18.)).child(tile(sign, 52., c.look, c.ink)).child(words))
            .child(if naming { self.name_form(&todo.title, cx) } else { buttons })
    }

    fn overview(&self, report: &Report, narrow: bool, c: Colours, cx: &mut Context<Self>) -> Div {
        let of = report.todo.len();
        let todo: Vec<_> = report.todo.iter().enumerate().map(|(n, todo)| self.todo(n, todo, of, c, cx)).collect();
        let mut kinds: BTreeMap<Kind, usize> = BTreeMap::new();
        for card in &report.devices {
            *kinds.entry(card.kind).or_default() += 1;
        }
        let present = report.devices.iter().filter(|card| card.present).count();
        let kinds = kinds.into_iter().map(|(kind, count)| {
            let label = kind_label(kind);
            let number = div().flex().items_center().gap_2().child(icon(Icon::of(kind), 24., c.ink)).child(div().text_size(size(24.)).font_weight(FontWeight::BOLD).child(count.to_string()));
            div().id(label).role(Role::ListItem).aria_label(format!("{label}: {count}")).flex_none().w(px(104.)).flex().flex_col().gap_1().child(number).child(div().text_size(size(14.)).text_color(c.muted).child(label))
        });
        let kinds = div().id("kinds").role(Role::List).aria_label("Devices by kind").flex().flex_wrap().gap_x_3().gap_y_4().children(kinds);
        let devices = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().flex().flex_wrap().items_baseline().gap_3().child(heading(2, 20., "In your network")).child(div().text_color(c.muted).child(say(format!("{} of {} are here now", present, report.devices.len())))))
            .child(kinds);
        let lately = report.lately.iter().take(MOST_CHANGES).enumerate().map(|(n, change)| {
            div().id(("change", n)).role(Role::ListItem).py_3().border_t_1().border_color(c.line).flex().items_center().gap_3().child(icon(Icon::Check, 22., c.ink)).child(div().flex_1().min_w_0().child(say(change.text.clone()))).child(div().flex_none().text_color(c.muted).child(say(change.when.clone())))
        });
        let lately = (report.todo.is_empty() && !report.lately.is_empty()).then(|| div().flex().flex_col().gap_3().child(heading(2, 20., "In the last 24 hours")).child(div().children(lately)));
        let line = of > 0;
        div()
            .child(self.band(report, narrow, c, cx))
            .child(
                self.pad(narrow)
                    .children(self.trouble(c))
                    .when(of > 0, |all| all.child(div().id("todo").role(Role::List).aria_label("What to look at").children(todo)))
                    .when(!report.devices.is_empty(), |all| all.child(devices.when(line, |all| all.pt(px(22.)).border_t_1().border_color(c.line))))
                    .children(lately),
            )
    }

    fn scrolls(&self, inner: Div) -> Div {
        div().relative().size_full().child(div().id("scrolls").size_full().overflow_y_scroll().track_scroll(&self.scroll).child(inner)).child(div().absolute().top_0().right_0().bottom_0().w(px(14.)).child(Scrollbar::vertical(&self.scroll)))
    }

    fn pad(&self, narrow: bool) -> Div {
        div().px(px(if narrow { 20. } else { 36. })).py(px(22.)).flex().flex_col().gap(px(24.))
    }

    /// What to do about it, step by step.
    fn advice(&self, n: usize, todo: &Todo, looking: bool, on_its_page: bool, c: Colours, cx: &mut Context<Self>) -> Stateful<Div> {
        let naming = self.naming.as_ref() == Some(&todo.id);
        let buttons = if todo.what == What::New {
            div().flex().child(self.know_button(&todo.id, &todo.title, cx).primary())
        } else {
            div().flex().flex_wrap().gap_2().child(self.look_button(&todo.id, looking, None, "Check again", cx).primary()).child(self.fine_button(todo, cx))
        };
        div()
            .id(("advice", n))
            .role(Role::Group)
            .aria_label(todo.title.clone())
            .flex()
            .flex_col()
            .gap_4()
            .when(n > 0, |all| all.pt(px(24.)).border_t_1().border_color(c.line))
            .child(heading(2, 20., if on_its_page { todo.advice.clone() } else { todo.title.clone() }))
            .child(say(todo.text.clone()))
            .when(!on_its_page, |all| all.child(heading(3, 17., todo.advice.clone())))
            .child(steps(&todo.steps, c))
            .child(if naming { self.name_form(&todo.title, cx) } else { buttons })
    }

    fn line(&self, n: usize, line: &Line, c: Colours, cx: &mut Context<Self>) -> Stateful<Div> {
        let look = line.level == Level::Look;
        let sign = div().flex_none().size(size(28.)).rounded_full().flex().items_center().justify_center().bg(if look { c.look } else { c.chip }).child(icon(if look { Icon::Alert } else { Icon::Check }, 18., c.ink));
        let undo = line.id.clone().filter(|_| !look).map(|id| {
            let ask = Ask::Forget { id };
            small_button(("not fine", n), "Not fine").accessibility_label(format!("Not fine: {}", line.text)).on_click(cx.listener(move |this, _, window, cx| this.settle(ask.clone(), window, cx)))
        });
        div()
            .id(("line", n))
            .role(Role::ListItem)
            .py(px(10.))
            .border_t_1()
            .border_color(c.line)
            .flex()
            .items_center()
            .gap_3()
            .child(sign)
            .child(div().flex_1().min_w_0().child(div().font_weight(FontWeight::MEDIUM).child(say(line.text.clone()))).child(div().text_size(size(14.)).text_color(c.muted).child(say(line.details.clone()))))
            .when(look, |row| row.child(div().flex_none().text_size(size(14.)).font_weight(FontWeight::SEMIBOLD).text_color(c.look_text).child(say("Look at this"))))
            .children(undo)
    }

    fn lines(&self, name: &'static str, lines: &[Line], c: Colours, cx: &mut Context<Self>) -> Stateful<Div> {
        let lines: Vec<_> = lines.iter().enumerate().map(|(n, line)| self.line(n, line, c, cx)).collect();
        div().id(name).role(Role::List).aria_label(name).children(lines)
    }

    /// "This computer" and "From outside".
    fn lines_page(&self, report: &Report, narrow: bool, c: Colours, cx: &mut Context<Self>) -> Div {
        let (n, what, more, lines) = if self.place == Place::Computer { (2, What::Program, COMPUTER_MORE, &report.here) } else { (3, What::Forward, OUTSIDE_MORE, &report.inside) };
        let (name, nothing) = (PLACES.get(n).copied().unwrap_or_default(), NOTHING.get(n - 1).copied().unwrap_or_default());
        let advice: Vec<_> = report.todo.iter().filter(|todo| todo.what == what).enumerate().map(|(n, todo)| self.advice(n, todo, report.looking, false, c, cx)).collect();
        self.pad(narrow)
            .pt(px(30.))
            .child(div().flex().flex_col().gap_2().child(title(32., name, &self.top)).child(div().text_color(c.muted).child(say(more))))
            .children(self.trouble(c))
            .children(advice)
            .child(if lines.is_empty() { div().child(say(nothing)).into_any_element() } else { self.lines(name, lines, c, cx).into_any_element() })
    }

    fn device_page(&self, report: &Report, card: &Card, narrow: bool, c: Colours, cx: &mut Context<Self>) -> Div {
        let todo: Vec<_> = report.todo.iter().filter(|todo| todo.device.as_ref() == Some(&card.id) && todo.what != What::Forward).cloned().collect();
        // One among many new ones has no line of its own.
        let nameless = !card.known && !todo.iter().any(|todo| todo.what == What::New);
        let naming = self.naming.as_ref() == Some(&card.id) && !todo.iter().any(|todo| todo.id == card.id);
        let looks = !todo.is_empty() || nameless;
        let back = if self.back == Place::Overview { (PLACES[0], Place::Overview) } else { (PLACES[1], Place::Devices) };
        let id = card.id.clone();
        let rename = |label: &'static str, cx: &mut Context<Self>| button("rename", label).on_click(cx.listener(move |this, _, window, cx| this.begin_name(&id, window, cx)));
        let forget = Ask::Forget { id: card.id.clone() };
        let buttons = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .when(card.known, |row| row.child(rename("Rename", cx)))
            .when(nameless, |row| row.child(self.know_button(&card.id, &card.title, cx).primary()))
            .when(card.known && !card.own, |row| row.child(button("forget", "I don't know it").ghost().on_click(cx.listener(move |this, _, window, cx| this.settle(forget.clone(), window, cx)))));
        let band = div()
            .flex_none()
            .bg(if looks { c.look } else { c.fine })
            .px(px(if narrow { 20. } else { 36. }))
            .pt_4()
            .pb(px(26.))
            .flex()
            .flex_col()
            .gap_3()
            .child(div().flex().child(back_button(back.0, c).on_click(cx.listener(move |this, _, window, cx| this.go(back.1.clone(), window, cx)))))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_5()
                    .child(tile(Icon::of(card.kind), 76., c.ink, if looks { c.look } else { c.fine }))
                    .child(div().flex_grow_1().flex_basis(px(240.)).min_w_0().flex().flex_col().gap_1().child(title(32., card.title.clone(), &self.top)).child(say(card.about.clone())).child(say(card.seen.clone())))
                    .child(if naming { self.name_form(&card.title, cx) } else { buttons }),
            );
        let advice: Vec<_> = todo.iter().enumerate().map(|(n, todo)| self.advice(n, todo, report.looking, true, c, cx)).collect();
        let doors = if card.lines.is_empty() { div().child(say("No open door found.")).into_any_element() } else { self.lines("Open doors", &card.lines, c, cx).into_any_element() };
        let more = small_button("more", "Addresses and other details").aria_expanded(self.details).on_click(cx.listener(|this, _, _, cx| {
            this.details = !this.details;
            cx.notify();
        }));
        let right = div()
            .flex_grow_1()
            .flex_basis(px(280.))
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading(2, 20., "Open doors"))
            .child(doors)
            .child(div().pt_1().flex().child(more))
            .when(self.details, |all| all.child(say(card.details.clone())));
        div().child(band).child(
            self.pad(narrow).children(self.trouble(c)).child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x(px(40.))
                    .gap_y(px(28.))
                    .when(!advice.is_empty(), |all| all.child(div().flex_grow(1.5).flex_basis(px(360.)).min_w_0().flex().flex_col().gap(px(24.)).children(advice)))
                    .child(right),
            ),
        )
    }

    fn row(&self, ix: usize, narrow: bool, c: Colours, cx: &mut Context<Self>) -> AnyElement {
        let Service::Here(report) = &self.service else { return div().into_any_element() };
        let Some(card) = report.devices.get(ix) else { return div().into_any_element() };
        let group = |card: &Card| if looks(card) { "Look at these" } else if card.present { "Here now" } else { "Away" };
        let first = ix.checked_sub(1).and_then(|before| report.devices.get(before)).is_none_or(|before| group(before) != group(card));
        let hot = looks(card);
        let door = card.lines.iter().find(|line| line.level == Level::Look).map(|line| line.text.clone());
        let note = if card.known { door.unwrap_or_else(|| card.about.clone()) } else { format!("New. {}", card.about) };
        let id = card.id.clone();
        let open = Button::new(("device", ix))
            .ghost()
            .accessibility_label(format!("{}, {note}", card.title))
            .flex_1()
            .min_w_0()
            .h(size(64.))
            .px_2()
            .rounded(ButtonRounded::Size(px(12.)))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(tile(Icon::of(card.kind), 44., if hot { c.look } else { c.chip }, c.ink))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_size(size(16.)).font_weight(FontWeight::SEMIBOLD).truncate().child(card.title.clone()))
                            .child(div().text_size(size(14.)).text_color(if hot { c.look_text } else { c.muted }).truncate().child(note)),
                    ),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.go(Place::Device(id.clone()), window, cx)));
        let naming = self.naming.as_ref() == Some(&card.id);
        div()
            .px(px(if narrow { 12. } else { 28. }))
            .when(first, |all| all.child(div().px_2().pt_4().pb_1().text_color(c.muted).child(heading(2, 14., group(card)))))
            .child(div().id(("row", ix)).role(Role::ListItem).aria_position_in_set(ix + 1).aria_size_of_set(report.devices.len()).flex().items_center().gap_2().child(open).when(!card.known && !naming, |row| row.child(self.know_button(&card.id, &card.title, cx))))
            .when(naming, |all| all.child(div().px_2().pb_3().child(self.name_form(&card.title, cx))))
            .into_any_element()
    }

    fn devices(&self, report: &Report, narrow: bool, c: Colours, cx: &mut Context<Self>) -> Div {
        let name = report.network.as_ref().map(|network| network.name.clone());
        let head = div().flex_none().px(px(if narrow { 20. } else { 36. })).pt(px(30.)).flex().flex_col().gap_2().child(title(32., PLACES[1], &self.top)).children(name.map(|name| div().text_color(c.muted).child(say(name)))).children(self.trouble(c));
        let rows = if report.devices.is_empty() {
            div().px(px(if narrow { 20. } else { 36. })).py_4().child(say(NOTHING[0])).into_any_element()
        } else {
            div()
                .id("devices")
                .role(Role::List)
                .aria_label("Devices on this network")
                .relative()
                .size_full()
                .child(list(self.list.clone(), cx.processor(move |this, ix, _, cx| this.row(ix, narrow, c, cx))).size_full())
                .child(div().absolute().top_0().right_0().bottom_0().w(px(14.)).child(Scrollbar::vertical(&self.list)))
                .into_any_element()
        };
        div().size_full().flex().flex_col().child(head).child(div().flex_1().min_h_0().child(rows))
    }
}

/// macOS only lets us see the network after a question of its own. On a real Mac (27.3.1), it didn't ask when only the service tried. So the window
/// does what Apple recommends: it connects to neighbours that don't exist. That sends nothing. Only call this after a yes.
/// https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy
fn make_the_mac_ask() {
    if cfg!(all(target_os = "macos", not(test))) {
        for interface in 1..=MOST_INTERFACES {
            if let Ok(socket) = UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0)) {
                let _ = socket.connect(SocketAddrV6::new(NOBODY_THERE, 9, 0, interface));
            }
        }
    }
}

/// Buttons with the same label need different ids.
fn name_of(what: &str, id: &str) -> SharedString {
    format!("{what} {id}").into()
}

fn looks(card: &Card) -> bool {
    !card.known || card.lines.iter().any(|line| line.level == Level::Look)
}

fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Router => "Router",
        Kind::Computer => "Computers",
        Kind::Phone => "Phones, tablets",
        Kind::Tv => "TV, speakers",
        Kind::Camera => "Cameras",
        Kind::Home => "Smart home",
        Kind::Printer => "Printers",
        Kind::Other => "Others",
    }
}

fn back_button(to: &'static str, c: Colours) -> Button {
    Button::new("back").link().role(Role::Button).accessibility_label(format!("Back to {to}")).h(size(36.)).child(div().flex().items_center().gap_1().text_size(size(16.)).font_weight(FontWeight::SEMIBOLD).child(icon(Icon::Left, 20., c.ink)).child(to))
}

/// What to look for in the settings of a Mac.
fn switch(c: Colours) -> Div {
    let knob = div().flex_none().w(px(46.)).h(px(28.)).rounded_full().bg(c.accent).p(px(3.)).flex().justify_end().child(div().size(px(22.)).rounded_full().bg(c.on));
    let row = div().py_3().border_y_1().border_color(c.line).flex().items_center().gap_3().child(owl(34., Mood::Fine, c)).child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child("Watchling")).child(knob);
    let card = div().w(px(290.)).p(px(18.)).rounded(px(16.)).bg(c.card).flex().flex_col().gap_3().child(div().flex().items_center().gap_2().font_weight(FontWeight::BOLD).child(icon(Icon::Left, 20., c.ink)).child("Local Network")).child(row).child(div().text_size(size(14.)).text_color(c.muted).child("This is the switch to look for."));
    div().h_full().p_4().flex().items_center().child(card)
}

impl Render for Main {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (c, narrow) = (colours(cx), window.viewport_size().width < NARROW);
        let whole = div().size_full().bg(c.ground).text_color(c.ink).text_size(size(16.)).line_height(relative(1.45));
        let Service::Here(report) = &self.service else { return whole.child(self.nobody(narrow, c, cx)) };
        if let Some(network) = &report.network
            && let Some(page) = network.question.as_ref().or(network.hidden.as_ref())
        {
            return whole.child(self.page(page, network, narrow, c, cx));
        }
        let card = if let Place::Device(id) = &self.place { report.devices.iter().find(|card| card.id == *id) } else { None };
        let main = div().flex_1().min_w_0().min_h_0();
        let main = if let Some(card) = card {
            main.child(self.scrolls(self.device_page(report, card, narrow, c, cx)))
        } else {
            match self.place {
                Place::Overview => main.child(self.scrolls(self.overview(report, narrow, c, cx))),
                Place::Computer | Place::Outside => main.child(self.scrolls(self.lines_page(report, narrow, c, cx))),
                Place::Devices | Place::Device(_) => main.child(self.devices(report, narrow, c, cx)),
            }
        };
        whole.flex().when(narrow, |all| all.flex_col()).child(self.side(report, narrow, c, cx)).child(main)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{KeyUpEvent, Keystroke, TestAppContext, VisualTestContext, size};
    use link::{Change, Network, Server};
    use serde_json::Value;
    use std::sync::{Arc, Mutex};
    use std::{env, fs, process, thread};

    fn page(title: &str, settings: bool) -> Page {
        Page { title: title.into(), text: format!("Text of {title}"), points: vec!["One".into(), "Two".into()], never: vec!["Never three".into()], note: "A note".into(), settings, waiting: false, again: true }
    }

    fn report(allowed: bool, number: u64) -> Report {
        let line = |id: &str, level, text: &str| Line { id: Some(id.into()), level, text: text.into(), details: format!("Details of {text}") };
        let card = |id: &str, kind, title: &str, known, lines| Card { id: id.into(), kind, title: title.into(), about: format!("About {title}"), seen: format!("{title} was seen"), details: format!("Address of {title}"), known, own: id == "own", present: id != "old", lines };
        let todo = |what, id: &str, device: &str, title: &str| Todo { what, id: id.into(), device: Some(device.into()), kind: Kind::Camera, title: title.into(), text: format!("Text of {title}"), advice: format!("Advice for {title}"), steps: vec![format!("Step for {title}")] };
        Report {
            number,
            level: Level::Look,
            headline: "3 things to look at".into(),
            more: "Last look: just now.".into(),
            todo: vec![todo(What::Forward, "forward", "cam", "Open to the Internet"), todo(What::Door, "door", "cam", "An old door"), todo(What::New, "new", "new", "New: a phone")],
            lately: vec![Change { text: "Only when nothing is to do".into(), when: "just now".into() }],
            network: Some(Network { id: "home".into(), name: "192.168.1.0/24".into(), question: (!allowed).then(|| page("May I look around?", false)), hidden: None, allowed }),
            looking: false,
            devices: vec![
                card("cam", Kind::Camera, "Camera", true, vec![line("door", Level::Look, "Door of the camera")]),
                card("new", Kind::Phone, "Phone", false, Vec::new()),
                card("own", Kind::Computer, "Laptop", true, Vec::new()),
                card("old", Kind::Printer, "Printer", true, Vec::new()),
            ],
            inside: vec![line("forward", Level::Look, "The Internet can reach the camera")],
            here: vec![line("here", Level::Fine, "postgres answers")],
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

    fn silent(cx: &mut VisualTestContext, words: &str) {
        let (all, _) = heard(cx);
        assert!(!all.iter().any(|heard| heard == words), "{words:?} doesn't belong in {all:?}");
    }

    /// Without a mouse: Tab until it has the focus.
    fn go_to(cx: &mut VisualTestContext, name: &str) {
        let mut met = Vec::new();
        for _ in 0..30 {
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

    fn open(cx: &mut TestAppContext, home: PathBuf) -> (Entity<Main>, &mut VisualTestContext) {
        cx.update(gpui_component::init);
        let mut main = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Main::new(home, window, cx));
            main = Some(view.clone());
            gpui_component::Root::new(view, window, cx)
        });
        cx.simulate_resize(size(px(1120.), px(900.)));
        cx.simulate_accessibility_activation();
        (main.unwrap(), cx)
    }

    #[gpui::test]
    fn the_whole_app_with_a_screen_reader_and_a_keyboard(cx: &mut TestAppContext) {
        let home = env::temp_dir().join(format!("wl-app-{}", process::id()));
        fs::create_dir_all(&home).unwrap();
        let (_, cx) = open(cx, home.clone());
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
        hears(cx, &["May I look around?", "Text of May I look around?", "One", "Two", "Never three", "A note", "No, only listen"]);
        silent(cx, "3 things to look at");
        silent(cx, "192.168.1.0/24");
        press(cx, "Which network is this?");
        hears(cx, &["192.168.1.0/24"]);
        press(cx, "Yes, look around");

        hears(cx, &["3 things to look at", "Last look: just now.", "Open to the Internet", "Text of An old door", "New: a phone", "Cameras: 1", "Phones, tablets: 1", "3 of 4 are here now", GOES_ON, "Only listen"]);
        silent(cx, "Only when nothing is to do");
        press(cx, "Look again");
        hears(cx, &["Not now"]);
        press(cx, "I know it: New: a phone");
        assert_eq!(heard(cx).1, "Name: New: a phone", "one can type right away");
        cx.simulate_input("Alex");
        enter(cx);
        assert_eq!(heard(cx).1, "3 things to look at", "the field is gone, and the keyboard goes on at the top of the page");

        press(cx, "How to fix it: An old door");
        assert_eq!(heard(cx).1, "Camera", "a screen reader begins with the name of the new page");
        hears(cx, &["About Camera", "Camera was seen", "Advice for An old door", "Step for An old door", "Door of the camera", "Details of Door of the camera", "Look at this", "Rename", "Check again"]);
        silent(cx, "Address of Camera");
        press(cx, "Addresses and other details");
        hears(cx, &["Address of Camera"]);
        press(cx, "This is fine: An old door");
        press(cx, "Back to Overview");
        assert_eq!(heard(cx).1, "3 things to look at");

        press(cx, "Devices, 4");
        hears(cx, &["Look at these", "Camera, Door of the camera", "Phone, New. About Phone", "I know it: Phone", "Here now", "Laptop, About Laptop", "Away", "Printer, About Printer"]);
        press(cx, "Laptop, About Laptop");
        hears(cx, &["No open door found.", "Rename"]);
        silent(cx, "I don't know it");
        press(cx, "Back to Devices");
        press(cx, "Printer, About Printer");
        press(cx, "I don't know it");

        press(cx, "This computer");
        hears(cx, &[COMPUTER_MORE, "Details of postgres answers"]);
        press(cx, "Not fine: postgres answers");
        press(cx, "From outside, 1 to look at");
        hears(cx, &["Advice for Open to the Internet", "The Internet can reach the camera"]);
        press(cx, "I want this: Open to the Internet");
        press(cx, "Stop watching");
        cx.run_until_parked();

        let know = |id: &str, name: Option<&str>| Ask::Know { id: id.into(), name: name.map(Into::into) };
        let forget = |id: &str| Ask::Forget { id: id.into() };
        assert_eq!(*asked.lock().unwrap(), [Ask::Allow { network: "home".into(), yes: true }, know("new", Some("Alex")), know("door", None), forget("old"), forget("here"), know("forward", None), Ask::Stop]);
        fs::remove_dir_all(home).unwrap();
    }

    #[gpui::test]
    fn never_a_dead_end(cx: &mut TestAppContext) {
        let (main, cx) = open(cx, env::temp_dir().join("wl-app-nowhere"));
        cx.run_until_parked();
        let show = |cx: &mut VisualTestContext, answer, place: &str| main.update_in(cx, |main, window, cx| main.show(Some(answer), place, window, cx));

        show(cx, Answer::No("What?".into()), "");
        hears(cx, &[OLD, OLD_MORE, "Start it again"]);

        for settings in [true, false] {
            let mut hidden = report(false, 1);
            hidden.network = Some(Network { question: None, hidden: Some(page("Hidden", settings)), ..hidden.network.unwrap() });
            show(cx, Answer::Report(Box::new(hidden)), "");
            hears(cx, &["Hidden", "One", "Two", "Try again", "Only listen"]);
            assert_eq!(heard(cx).0.contains(&"Open the settings".into()), settings);
        }
        let mut waiting = report(false, 1);
        waiting.network = Some(Network { question: None, hidden: Some(Page { waiting: true, ..page("Hidden", false) }), ..waiting.network.unwrap() });
        show(cx, Answer::Report(Box::new(waiting)), "");
        hears(cx, &["Hidden", MOMENT, "Only listen"]);
        silent(cx, "Try again");
        // Nothing helps here, so we don't offer it.
        let mut helpless = report(false, 1);
        helpless.network = Some(Network { question: None, hidden: Some(Page { again: false, ..page("Hidden", false) }), ..helpless.network.unwrap() });
        show(cx, Answer::Report(Box::new(helpless)), "");
        hears(cx, &["Hidden", "Only listen"]);
        silent(cx, "Try again");
        silent(cx, "Open the settings");

        // Somebody looks at a device, and it is gone from the list.
        show(cx, Answer::Report(Box::new(report(true, 2))), "cam");
        hears(cx, &["About Camera"]);
        show(cx, Answer::Report(Box::new(Report { devices: Vec::new(), ..report(true, 3) })), "");
        hears(cx, &["Devices", NOTHING[0]]);
        let quiet = Report { level: Level::Fine, headline: "All fine".into(), todo: Vec::new(), ..report(true, 4) };
        show(cx, Answer::Report(Box::new(quiet)), "overview");
        hears(cx, &["All fine", "In the last 24 hours", "Only when nothing is to do", "just now"]);
    }
}
