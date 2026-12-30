use std::io;
use windows_sys::{
    Win32::UI::{
        Shell::{NIF_GUID, NIF_INFO, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW},
        WindowsAndMessaging::{
            KillTimer, PostMessageW, SetMenuDefaultItem, SetTimer, WM_APP, WM_COMMAND,
        },
    },
    core::GUID,
};

/// A numeric-only message destination. Does not own the window.
#[derive(Clone, Copy)]
pub struct TrayTarget(isize);

impl TrayTarget {
    pub fn new(hwnd: isize) -> Self {
        Self(hwnd)
    }

    pub fn quit(self) -> bool {
        // SAFETY: numeric window message, no borrowed arguments.
        unsafe {
            PostMessageW(
                self.0 as _,
                windows_sys::Win32::UI::WindowsAndMessaging::WM_QUIT,
                0,
                0,
            ) != 0
        }
    }
    pub fn wake(self) -> bool {
        // SAFETY: WM_NULL has no borrowed arguments and no action.
        unsafe { PostMessageW(self.0 as _, 0, 0, 0) != 0 }
    }

    pub fn command(self, command: u16) -> bool {
        // SAFETY: WM_COMMAND carries integer parameters, never borrowed pointers.
        unsafe { PostMessageW(self.0 as _, WM_COMMAND, usize::from(command), 0) != 0 }
    }

    pub fn set_timer(self, id: usize, delay_ms: u32) -> bool {
        // SAFETY: numeric HWND and timer ID; WM_TIMER carries no borrowed data.
        unsafe { SetTimer(self.0 as _, id, delay_ms, None) != 0 }
    }

    pub fn kill_timer(self, id: usize) {
        // SAFETY: only the specified numeric timer on this HWND is removed.
        unsafe { KillTimer(self.0 as _, id) };
    }

    pub fn refresh(self, message: u32, delayed: bool) -> bool {
        if !(WM_APP..=0xbfff).contains(&message) {
            return false;
        }
        // SAFETY: private application message with integer parameters only.
        unsafe { PostMessageW(self.0 as _, message, usize::from(delayed), 0) != 0 }
    }
}

fn terminated<const N: usize>(text: &str) -> [u16; N] {
    let mut units = text.encode_utf16();
    std::array::from_fn(|i| {
        if i + 1 == N {
            0
        } else {
            units.next().unwrap_or(0)
        }
    })
}

/// Show a legacy maintenance notification for the tray-icon-owned GUID.
/// No ownership of the icon or its window is transferred.
pub fn balloon(hwnd: isize, guid: u128, title: &str, message: &str) -> io::Result<()> {
    let data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd as _,
        uFlags: NIF_GUID | NIF_INFO,
        szInfo: terminated(message),
        szInfoTitle: terminated(title),
        guidItem: GUID::from_u128(guid),
        ..Default::default()
    };
    // SAFETY: the structure is initialized; the shell copies its text.
    if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Mark the first item of a live, borrowed popup menu as its default.
pub fn default_menu_item(menu: isize) {
    // SAFETY: the shell validates the numeric menu handle, and no pointer
    // or menu ownership is transferred.
    unsafe { SetMenuDefaultItem(menu as _, 0, 1) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_buffers_are_terminated_and_truncated() {
        assert_eq!(terminated::<4>("abcdef"), [97, 98, 99, 0]);
        assert_eq!(terminated::<4>("a"), [97, 0, 0, 0]);
    }
}
