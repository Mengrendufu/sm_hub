#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod components;
mod machines;
mod shell;
mod style;

#[cfg(windows)]
mod winfile;

use gpui_kit::*;
use shell::Workspace;

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
            style::install(cx);
            let bounds = Bounds::centered(None, size(px(1400.0), px(1000.0)), cx);
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("sm_hub".into()),
                    ..Default::default()
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                let workspace = cx.new(|cx| Workspace::new(window, cx));
                let focus = workspace.read(cx).focus_handle();
                window.focus(&focus, cx);
                workspace
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
