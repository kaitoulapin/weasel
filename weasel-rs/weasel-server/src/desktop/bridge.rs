use super::{
    host::{self, Commands, Desktop},
    tray::TrayMailbox,
};

#[allow(
    unsafe_code,
    reason = "CXX generated native renderer and message-window boundary"
)]
#[cxx::bridge(namespace = "weasel::desktop")]
pub(super) mod native {
    extern "Rust" {
        #[cxx_name = "desktop_state"]
        type Desktop;
        #[cxx_name = "command_queue"]
        type Commands;
        #[cxx_name = "tray_mailbox"]
        type TrayMailbox;
        fn mailbox(self: &Desktop) -> &TrayMailbox;
        fn commands(self: &Desktop) -> &Commands;
        fn message_loop(self: &Desktop) -> i32;
        fn renderer_preferences(self: &Desktop, mode: u8, priority: u8);
        fn ids(self: &Commands) -> Vec<u16>;
        fn enqueue(self: &Commands, id: u16) -> bool;
        fn bind(self: &TrayMailbox, hwnd: isize, message: u32);
        fn submit(
            self: &TrayMailbox,
            visible: bool,
            disabled: bool,
            ascii: bool,
            chinese_icon: &[u16],
            ascii_icon: &[u16],
            delayed: bool,
        );
        fn mark_ready(self: &TrayMailbox);
        fn disable(self: &TrayMailbox);
    }

    unsafe extern "C++" {
        include!("server_host.h");
        #[cxx_name = "native_host"]
        type NativeHost;
        fn create_native_host() -> Result<UniquePtr<NativeHost>>;
        fn start_window(self: Pin<&mut NativeHost>) -> Result<isize>;
        fn initialize_renderer(self: Pin<&mut NativeHost>) -> Result<()>;
        fn tray_visible(self: &NativeHost) -> bool;
        #[allow(dead_code)]
        fn independent_render_mode(self: &NativeHost) -> u8;
        #[allow(dead_code)]
        fn renderer_priority(self: &NativeHost) -> u8;
        fn run(self: Pin<&mut NativeHost>, desktop: &Desktop) -> Result<i32>;
        fn shutdown(self: Pin<&mut NativeHost>) -> Result<()>;
    }
}

/// Windows CRT entry point. The raw tail is the CRT's original NUL-terminated
/// WinMain command line, not a reconstructed argument list.
///
/// # Safety
/// Invoked by wWinMainCRTStartup with the documented WinMain ABI.
#[allow(unsafe_code, reason = "Windows CRT entry ABI")]
#[unsafe(no_mangle)]
pub unsafe extern "system" fn wWinMain(
    _instance: isize,
    _previous: isize,
    tail: *const u16,
    _show: i32,
) -> i32 {
    let result = std::panic::catch_unwind(|| {
        let mut length = 0;
        if !tail.is_null() {
            // SAFETY: the CRT supplies a readable, NUL-terminated command tail.
            while unsafe { *tail.add(length) } != 0 {
                length += 1;
            }
        }
        let command_line = if tail.is_null() {
            &[]
        } else {
            // SAFETY: scanned the entire readable range above.
            unsafe { std::slice::from_raw_parts(tail, length) }
        };
        host::run(command_line)
    });
    match result {
        Ok(Ok(code)) => code,
        Ok(Err(error)) => {
            weasel_platform::desktop::log(&error.to_string());
            -1
        }
        Err(_) => {
            weasel_platform::desktop::log("server panicked");
            -1
        }
    }
}
