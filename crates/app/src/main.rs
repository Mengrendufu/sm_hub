mod application;
mod cli;
mod style;
mod ui;

#[cfg(target_os = "windows")]
mod windows_console {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleWindow() -> *mut std::ffi::c_void;
        fn GetConsoleProcessList(processes: *mut u32, count: u32) -> u32;
        fn FreeConsole() -> i32;
    }

    /// A console-subsystem executable launched from Explorer owns a fresh
    /// console; detach it before opening the GUI. When launched from an
    /// existing terminal, keep the shared console attached.
    pub fn detach_owned_console() {
        unsafe {
            if GetConsoleWindow().is_null() {
                return;
            }
            let mut first_process = 0u32;
            if GetConsoleProcessList(&mut first_process, 1) <= 1 {
                let _ = FreeConsole();
            }
        }
    }
}

use gpui_kit::component::TitleBar;
use gpui_kit::*;
use ui::input_router::{InputRouter, UiAction};

fn main() {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if cli::is_cli_invocation(&args) {
        let code = {
            let stdout = std::io::stdout();
            let stderr = std::io::stderr();
            let mut out = stdout.lock();
            let mut err = stderr.lock();
            let code = cli::run(&args, &mut out, &mut err);
            let _ = std::io::Write::flush(&mut out);
            let _ = std::io::Write::flush(&mut err);
            code
        };
        std::process::exit(code);
    }
    let startup_path = args.first().cloned().map(std::path::PathBuf::from);
    #[cfg(target_os = "windows")]
    windows_console::detach_owned_console();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
            cx.bind_keys(InputRouter::bindings());
            style::install(cx);
            let bounds = Bounds::centered(None, size(px(960.0), px(640.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                let root = cx.new(|cx| ui::RootView::new(window, cx));
                let root_for_input = root.downgrade();
                cx.intercept_keystrokes(move |event, _window, cx| {
                    if matches!(
                        InputRouter::resolve_keystroke(&event.keystroke),
                        Some(UiAction::ClearFocus)
                    ) {
                        let _ = root_for_input.update(cx, |root, cx| {
                            root.dispatch_ui_action(UiAction::ClearFocus, cx)
                        });
                    }
                })
                .detach();
                if let Some(path) = startup_path {
                    root.update(cx, |root, cx| root.open_startup_model(path, cx));
                }
                root
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
