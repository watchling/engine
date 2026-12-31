//! The window of Watchling. It shows what the service says and passes on what the person wants. It has no rights of its own.

// Without this, Windows opens a black console window next to the app.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod view;

use gpui::{App, AppContext, Bounds, SharedString, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use gpui_component::{Root, Theme};
use std::process::{Command, Stdio};
use std::{env, io};

fn main() {
    let Ok(home) = link::home() else { return };
    gpui_platform::application().run(move |cx: &mut App| {
        gpui_component::init(cx);
        // The window is all there is to the app. The service goes on without it.
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(780.), px(720.)), cx))),
            window_min_size: Some(size(px(420.), px(360.))),
            titlebar: Some(TitlebarOptions { title: Some(SharedString::from("Watchling")), ..TitlebarOptions::default() }),
            ..WindowOptions::default()
        };
        let open = cx.open_window(options, move |window, cx| {
            Theme::sync_system_appearance(Some(window), cx);
            window.observe_window_appearance(|window, cx| Theme::sync_system_appearance(Some(window), cx)).detach();
            let view = cx.new(|cx| view::Main::new(home, window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        });
        cx.spawn(async move |cx| {
            if open.await.is_err() {
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        // Comes to the front by itself when a person opens it, and never pushes itself before something else.
        cx.activate(false);
    });
}

/// Starts the service that lies next to this program. It goes on when the window closes.
pub fn start_service() -> io::Result<()> {
    let program = env::current_exe()?.with_file_name(format!("watchling{}", env::consts::EXE_SUFFIX));
    let mut command = Command::new(program);
    command.arg("serve").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    // CREATE_NO_WINDOW, for the same reason.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    command.spawn().map(|_| ())
}
