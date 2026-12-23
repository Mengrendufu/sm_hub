#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod application;
mod style;
mod ui;

use gpui_kit::component::TitleBar;
use gpui_kit::*;

fn main() {
    let startup_path = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
            // Global model history owns Ctrl-Z/Ctrl-Y. Disable the focused
            // text input's local undo bindings so they cannot consume the
            // shortcuts before RootView handles them.
            cx.bind_keys([
                KeyBinding::new("ctrl-z", NoAction, Some("Input")),
                KeyBinding::new("ctrl-y", NoAction, Some("Input")),
            ]);
            style::install(cx);
            let bounds = Bounds::centered(None, size(px(960.0), px(640.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                let root = cx.new(|cx| ui::RootView::new(window, cx));
                if let Some(path) = startup_path {
                    root.update(cx, |root, cx| root.open_startup_model(path, cx));
                }
                root
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
