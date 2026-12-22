#![cfg_attr(windows, windows_subsystem = "windows")]
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(windows)]
mod appearance;
#[cfg(windows)]
mod color_picker;
#[cfg(windows)]
mod localization;
#[cfg(windows)]
mod scrollbar;
#[cfg(windows)]
mod view;

#[cfg(windows)]
mod preview;
#[cfg(windows)]
mod theme_editor;

#[cfg(windows)]
fn main() {
    use gpui::{
        App, AppContext, Bounds, QuitMode, SharedString, TitlebarOptions,
        WindowBackgroundAppearance, WindowBounds, WindowOptions, px, size,
    };

    let page = view::Page::from_launch_args(std::env::args_os().skip(1));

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
            let bounds = Bounds::centered(None, size(px(960.), px(680.)), cx);
            let window = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(680.), px(440.))),
                    window_background,
                    titlebar: Some(TitlebarOptions {
                        title: Some(SharedString::from(localization::tr("window-title"))),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                move |window, cx| cx.new(|cx| view::Settings::new(window, mica, page, cx)),
            );
            cx.spawn(async move |cx| {
                if let Err(err) = window.await {
                    let mut args = fluent_bundle::FluentArgs::new();
                    args.set("error", format!("{err:#}"));
                    eprintln!("{}", localization::tr_args("window-open-failed", &args));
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
