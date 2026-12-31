//! How Watchling looks: its colours, its icons, its owl, and the pieces that every page is made of.

use gpui::{AnyElement, App, Div, ElementId, FocusHandle, FontWeight, Hsla, Rems, Role, SharedString, Stateful, Svg, Text, Window, div, prelude::*, px, relative, rems, rgb, svg, text};
use gpui_component::button::{Button, ButtonRounded, ButtonVariants};
use gpui_component::{ActiveTheme, Theme};
use link::Kind;

/// Each text on its background has a contrast of at least 5.5 to 1.
#[derive(Clone, Copy)]
pub struct Colours {
    pub ground: Hsla,
    pub side: Hsla,
    pub card: Hsla,
    pub ink: Hsla,
    pub muted: Hsla,
    pub line: Hsla,
    pub accent: Hsla,
    pub on: Hsla,
    /// Something needs a look. Never without a word that says so, too.
    pub look: Hsla,
    pub look_text: Hsla,
    pub fine: Hsla,
    pub chip: Hsla,
    pub eye: Hsla,
    pub beak: Hsla,
}

pub fn colours(cx: &App) -> Colours {
    let make = |[ground, side, card, ink, muted, line, accent, on, look, look_text, fine, chip, eye, beak]: [u32; 14]| {
        let of = |hex| rgb(hex).into();
        Colours { ground: of(ground), side: of(side), card: of(card), ink: of(ink), muted: of(muted), line: of(line), accent: of(accent), on: of(on), look: of(look), look_text: of(look_text), fine: of(fine), chip: of(chip), eye: of(eye), beak: of(beak) }
    };
    if cx.theme().is_dark() {
        make([0x0F1B21, 0x0A1419, 0x1A2A32, 0xEAF2F5, 0xA3B8C2, 0x2F444E, 0x8FD3EC, 0x0A1419, 0x7A3412, 0xFFB38A, 0x1F4E55, 0x24373F, 0x0F1B21, 0xE2703A])
    } else {
        make([0xF3F6F7, 0xE3EBEE, 0xFFFFFF, 0x10242E, 0x47606C, 0xCFDADF, 0x0B4F6C, 0xFFFFFF, 0xFFB38A, 0x9A3412, 0xA9DDE0, 0xE3EBEE, 0xFFFFFF, 0xFFB38A])
    }
}

/// Light or dark, as the system is, and in our colours.
pub fn follow_system(window: &mut Window, cx: &mut App) {
    Theme::sync_system_appearance(Some(window), cx);
    paint(cx);
}

pub fn paint(cx: &mut App) {
    let c = colours(cx);
    Theme::update(cx, |theme| {
        theme.background = c.ground;
        theme.foreground = c.ink;
        theme.muted_foreground = c.muted;
        theme.border = c.line;
        theme.input = c.muted;
        theme.ring = c.accent;
        theme.caret = c.ink;
        theme.button = c.card;
        theme.button_foreground = c.ink;
        theme.button_hover = c.chip;
        theme.button_active = c.line;
        theme.primary = c.accent;
        theme.primary_foreground = c.on;
        theme.button_primary = c.accent;
        theme.button_primary_foreground = c.on;
        theme.button_primary_hover = c.accent.opacity(0.88);
        theme.button_primary_active = c.accent.opacity(0.76);
        theme.accent = c.chip;
        theme.accent_foreground = c.ink;
        theme.link = c.ink;
        theme.link_hover = c.accent;
        theme.link_active = c.accent;
    });
}

/// Sizes grow with the text size of the system.
pub fn size(points: f32) -> Rems {
    rems(points / 16.)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Router,
    Camera,
    Phone,
    Computer,
    Tv,
    Home,
    Printer,
    Other,
    Overview,
    Outside,
    Check,
    Never,
    Alert,
    Left,
    Again,
}

impl Icon {
    pub fn of(kind: Kind) -> Icon {
        match kind {
            Kind::Router => Icon::Router,
            Kind::Computer => Icon::Computer,
            Kind::Phone => Icon::Phone,
            Kind::Tv => Icon::Tv,
            Kind::Camera => Icon::Camera,
            Kind::Home => Icon::Home,
            Kind::Printer => Icon::Printer,
            Kind::Other => Icon::Other,
        }
    }

    fn lines(self) -> &'static str {
        match self {
            Icon::Router => r#"<rect x="3" y="13" width="18" height="7" rx="2"/><path d="M7 16.5h.01M11 16.5h.01M17 13V5M13.5 7.5a5 5 0 0 1 7 0"/>"#,
            Icon::Camera => r#"<circle cx="12" cy="10" r="6.5"/><circle cx="12" cy="10" r="2.3"/><path d="M8 20h8M12 16.5V20"/>"#,
            Icon::Phone => r#"<rect x="7" y="2.5" width="10" height="19" rx="2.5"/><path d="M11 18.5h2"/>"#,
            Icon::Computer => r#"<rect x="4.5" y="5" width="15" height="10.5" rx="1.5"/><path d="M2.5 19h19"/>"#,
            Icon::Tv => r#"<rect x="3" y="5" width="18" height="12" rx="1.5"/><path d="M8 20.5h8"/>"#,
            Icon::Home => r#"<path d="M9 17.5h6M10 20.5h4M8.5 14.5a6 6 0 1 1 7 0c-.6.5-1 1.2-1 2v1h-5v-1c0-.8-.4-1.5-1-2z"/>"#,
            Icon::Printer => r#"<path d="M7 9V3.5h10V9M7 17H4.5V11a2 2 0 0 1 2-2h11a2 2 0 0 1 2 2v6H17"/><rect x="7" y="14" width="10" height="6.5"/>"#,
            Icon::Other => r#"<rect x="4.5" y="4.5" width="15" height="15" rx="3"/><path d="M9.8 9.6a2.3 2.3 0 1 1 3.3 2.1c-.7.3-1.1.9-1.1 1.6M12 16h.01"/>"#,
            Icon::Overview => r#"<path d="M4 11l8-7 8 7v9h-5.5v-5.5h-5V20H4z"/>"#,
            Icon::Outside => r#"<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18"/>"#,
            Icon::Check => r#"<path d="M5 12.5l4.5 4.5L19 7.5"/>"#,
            Icon::Never => r#"<path d="M6.5 6.5l11 11M17.5 6.5l-11 11"/>"#,
            Icon::Alert => r#"<path d="M12 6v7.5M12 17.5h.01"/>"#,
            Icon::Left => r#"<path d="M14.5 6l-6 6 6 6"/>"#,
            Icon::Again => r#"<path d="M19.5 12a7.5 7.5 0 1 1-2.2-5.3M19.5 4v4h-4"/>"#,
        }
    }
}

/// Only its shape counts. The colour comes from outside.
fn shape(view: u32, inner: &str) -> Svg {
    svg().data(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {view} {view}">{inner}</svg>"#).as_bytes())
}

pub fn icon(icon: Icon, points: f32, colour: Hsla) -> Svg {
    let width = if matches!(icon, Icon::Check | Icon::Never | Icon::Alert) { 2.4 } else { 1.8 };
    let inner = format!(r##"<g fill="none" stroke="#000" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round">{}</g>"##, icon.lines());
    shape(24, &inner).flex_none().size(size(points)).text_color(colour)
}

pub fn tile(what: Icon, points: f32, back: Hsla, front: Hsla) -> Div {
    div().flex_none().size(size(points)).rounded(size(points / 4.)).flex().items_center().justify_center().bg(back).child(icon(what, points / 2., front))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mood {
    Asleep,
    Fine,
    Look,
}

pub fn owl(points: f32, mood: Mood, c: Colours) -> Div {
    let layer = |inner: &str, colour: Hsla| shape(32, inner).absolute().top_0().left_0().size_full().text_color(colour);
    let eyes = |r: f32, dx: f32, y: f32| format!(r#"<circle cx="{}" cy="{y}" r="{r}"/><circle cx="{}" cy="{y}" r="{r}"/>"#, 10.8 + dx, 21.2 + dx);
    let owl = div()
        .relative()
        .flex_none()
        .size(size(points))
        .child(layer(r#"<path d="M4.500 3.500C9 4 11 6.500 16 6.500S23 4 27.500 3.500C27 7 28.500 10 28.500 17 28.500 25 23 30 16 30S3.500 25 3.500 17C3.500 10 5 7 4.500 3.500z"/>"#, c.ink))
        .child(layer(r#"<path d="M14.600 19.500h2.800L16 22.300z"/>"#, c.beak));
    match mood {
        Mood::Asleep => owl.child(layer(r##"<path d="M7.500 15.500c1.500 2 5 2 6.500 0M18 15.500c1.500 2 5 2 6.500 0" fill="none" stroke="#000" stroke-width="1.500" stroke-linecap="round"/>"##, c.eye)),
        Mood::Fine => owl.child(layer(&eyes(4.1, 0., 15.), c.eye)).child(layer(&eyes(2., 0., 15.3), c.ink)),
        Mood::Look => owl.child(layer(&eyes(4.7, 0., 15.), c.eye)).child(layer(&eyes(2., 1.3, 16.2), c.ink)),
    }
}

/// Plain text that a screen reader gets, too.
pub fn say(words: impl Into<SharedString>) -> Text {
    let words = words.into();
    text!(id = ElementId::from(words.clone()), words)
}

pub fn heading(level: usize, points: f32, words: impl Into<SharedString>) -> Stateful<Div> {
    let words = words.into();
    div().id(ElementId::from(SharedString::from(format!("heading {words}")))).role(Role::Heading).aria_level(level).aria_label(words.clone()).text_size(size(points)).line_height(relative(1.12)).font_weight(FontWeight::BOLD).child(words)
}

/// The heading of a page. It gets the focus when the page opens, so that a screen reader begins there.
pub fn title(points: f32, words: impl Into<SharedString>, focus: &FocusHandle) -> Stateful<Div> {
    heading(1, points, words).track_focus(focus)
}

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    button_with(id, None, label)
}

pub fn button_with(id: impl Into<ElementId>, sign: Option<AnyElement>, label: impl Into<SharedString>) -> Button {
    let label = label.into();
    Button::new(id).accessibility_label(label.clone()).h(size(44.)).px(size(18.)).rounded(ButtonRounded::Size(px(10.))).child(div().flex().items_center().gap_2().text_size(size(16.)).font_weight(FontWeight::SEMIBOLD).children(sign).child(label))
}

/// For what is rarely needed.
pub fn small_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    let label = label.into();
    Button::new(id).link().accessibility_label(label.clone()).role(Role::Button).h(size(32.)).child(div().text_size(size(14.)).font_weight(FontWeight::SEMIBOLD).underline().child(label))
}

/// Numbered, as one comes after the other.
pub fn steps(steps: &[String], c: Colours) -> Div {
    div().flex().flex_col().gap_3().children(steps.iter().enumerate().map(|(n, step)| {
        let number = div().flex_none().size(size(28.)).rounded_full().bg(c.ink).text_color(c.ground).text_size(size(15.)).font_weight(FontWeight::BOLD).flex().items_center().justify_center().child((n + 1).to_string());
        div().id(("step", n)).role(Role::ListItem).aria_position_in_set(n + 1).aria_size_of_set(steps.len()).flex().gap_3().child(number).child(div().flex_1().min_w_0().pt(px(2.)).child(say(step.clone())))
    }))
}
