#![cfg_attr(windows, windows_subsystem = "windows")]
#![forbid(unsafe_code)]

#[cfg(windows)]
fn main() {
    use weasel_platform::graphics::independent::{
        RendererPriority, endpoint_name, run_endpoint, run_managed_endpoint,
        run_priority_fixture_endpoint,
    };
    match std::env::args().nth(1).as_deref() {
        Some("--endpoint") => match endpoint_name() {
            Ok(name) => println!("{name}"),
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            }
        },
        Some("--fixture") => {
            let Some(nonce) = std::env::args().nth(2).and_then(|s| s.parse::<u64>().ok()) else {
                std::process::exit(2);
            };
            let logging =
                weasel_platform::logging::start(weasel_platform::logging::Role::Renderer).ok();
            let _diagnostics = std::env::var_os("TEMP").and_then(|temp| {
                weasel_platform::render_diagnostics::start_renderer(
                    &std::path::PathBuf::from(temp).join("rime.weasel"),
                    weasel_platform::process::session_id().ok()?,
                )
                .ok()
            });
            let mode = std::env::args()
                .nth(3)
                .and_then(|s| s.parse::<u8>().ok())
                .unwrap_or(0);
            let priority = std::env::args()
                .nth(4)
                .map(|value| RendererPriority::from_config(Some(&value)));
            if let Err(error) = run_priority_fixture_endpoint(nonce, mode, priority) {
                weasel_platform::logging::warning("renderer", &error);
                eprintln!("{error}");
                drop(_diagnostics);
                drop(logging);
                std::process::exit(1);
            }
        }
        Some("--managed") => {
            let logging =
                weasel_platform::logging::start(weasel_platform::logging::Role::Renderer).ok();
            let _diagnostics = std::env::var_os("TEMP").and_then(|temp| {
                weasel_platform::render_diagnostics::start_renderer(
                    &std::path::PathBuf::from(temp).join("rime.weasel"),
                    weasel_platform::process::session_id().ok()?,
                )
                .ok()
            });
            let mode = std::env::args()
                .nth(2)
                .and_then(|s| s.parse::<u8>().ok())
                .unwrap_or(0);
            let priority = RendererPriority::from_config(std::env::args().nth(3).as_deref());
            if let Err(error) = run_managed_endpoint(mode, priority) {
                weasel_platform::logging::warning("renderer", &error);
                eprintln!("{error}");
                drop(_diagnostics);
                drop(logging);
                std::process::exit(1);
            }
        }
        None => {
            let logging =
                weasel_platform::logging::start(weasel_platform::logging::Role::Renderer).ok();
            if let Err(error) = run_endpoint() {
                weasel_platform::logging::warning("renderer", &error);
                eprintln!("{error}");
                drop(logging);
                std::process::exit(1);
            }
        }
        _ => std::process::exit(2),
    }
}
#[cfg(not(windows))]
fn main() {}
