#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod appearance;
#[cfg(windows)]
mod color_picker;
#[cfg(windows)]
mod dropdown;
#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "Win32 single-instance pipe and foreground activation"
)]
mod instance;
#[cfg(windows)]
mod localization;
#[cfg(windows)]
mod scrollbar;
#[cfg(windows)]
mod toggle;
#[cfg(windows)]
mod view;

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "native candidate preview and desktop color picker ABI"
)]
mod preview;
#[cfg(windows)]
mod theme_editor;

#[cfg(windows)]
fn main() {
    use gpui::{
        App, AppContext, Bounds, QuitMode, SharedString, TitlebarOptions,
        WindowBackgroundAppearance, WindowBounds, WindowOptions, px, size,
    };

    let requested_page = view::Page::from_launch_args(std::env::args_os().skip(1));
    let request = requested_page.map_or(instance::Request::Activate, instance::Request::Page);
    let (_primary, requests) = match instance::start(request) {
        Ok(instance::Start::Forwarded) => return,
        Ok(instance::Start::Primary(primary, requests)) => (primary, requests),
        Err(error) => {
            eprintln!("weasel-config-ui: single-instance activation failed: {error}");
            std::process::exit(1);
        }
    };
    let page = requested_page.unwrap_or_default();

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
                let window = match window.await {
                    Ok(window) => window,
                    Err(err) => {
                        let mut args = weasel_core::localization::FluentArgs::new();
                        args.set("error", format!("{err:#}"));
                        eprintln!("{}", localization::tr_args("window-open-failed", &args));
                        cx.update(|cx| cx.quit());
                        return;
                    }
                };
                while let Ok(request) = requests.recv().await {
                    if window
                        .update(cx, |state, window, cx| {
                            if let instance::Request::Page(page) = request {
                                state.request_page(page, cx);
                            }
                            window.activate_window();
                        })
                        .is_err()
                    {
                        break;
                    }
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
