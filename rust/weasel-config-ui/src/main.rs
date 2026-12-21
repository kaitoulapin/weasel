#![cfg_attr(windows, windows_subsystem = "windows")]
#![forbid(unsafe_code)]

#[cfg(windows)]
mod appearance;
#[cfg(windows)]
mod backend;
#[cfg(windows)]
mod view;

#[cfg(windows)]
fn main() {
    use gpui::{
        App, AppContext, Bounds, QuitMode, SharedString, TitlebarOptions,
        WindowBackgroundAppearance, WindowBounds, WindowOptions, px, size,
    };

    let exe = std::env::current_exe().expect("could not locate the settings executable");
    // GPUI uses DWMWA_SYSTEMBACKDROP_TYPE, available starting with Windows 11 22H2.
    let mica = windows_version::OsVersion::current().build >= 22621;
    let window_background = if mica {
        WindowBackgroundAppearance::MicaBackdrop
    } else {
        WindowBackgroundAppearance::Opaque
    };
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            let cli = backend::Cli::beside(&exe);
            let bounds = Bounds::centered(None, size(px(960.), px(680.)), cx);
            let window = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(680.), px(440.))),
                    window_background,
                    titlebar: Some(TitlebarOptions {
                        title: Some(SharedString::from("小狼毫设置")),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                move |_, cx| cx.new(|cx| view::Settings::new(cli, mica, cx)),
            );
            cx.spawn(async move |cx| {
                if let Err(err) = window.await {
                    eprintln!("Could not open Weasel settings: {err:#}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
}

#[cfg(not(windows))]
fn main() {
    eprintln!("weasel-config-ui is currently available only on Windows");
    std::process::exit(1);
}
