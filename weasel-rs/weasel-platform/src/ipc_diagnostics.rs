//! Opt-in IPC timing events on the existing RabbitIME.TsfComposition provider.
//! EventWriteString emits only numeric timing / command / session metadata.
use std::{fmt, ptr::null};
use windows_sys::{
    Win32::System::Diagnostics::Etw::{
        EventProviderEnabled, EventRegister, EventUnregister, EventWriteString, REGHANDLE,
    },
    core::GUID,
};

const PROVIDER: GUID = GUID {
    data1: 0x9f4e4338,
    data2: 0x3d96,
    data3: 0x4ad7,
    data4: [0xae, 0x64, 0x4b, 0xde, 0x3e, 0x78, 0xd7, 0x97],
};

pub struct IpcTrace(REGHANDLE);

impl IpcTrace {
    pub fn new() -> Self {
        let mut handle = 0;
        // SAFETY: the static provider ID and writable handle are valid; no callback.
        if unsafe { EventRegister(&PROVIDER, None, null(), &mut handle) } != 0 {
            handle = 0;
        }
        Self(handle)
    }

    pub fn event(&self, arguments: fmt::Arguments<'_>) {
        // SAFETY: the registration handle is owned and remains live.
        if self.0 == 0 || unsafe { EventProviderEnabled(self.0, 4, 0) } == 0 {
            return;
        }
        let text: Vec<u16> = arguments.to_string().encode_utf16().chain([0]).collect();
        // SAFETY: the terminated UTF-16 data lives through the synchronous call.
        unsafe {
            EventWriteString(self.0, 4, 0, text.as_ptr());
        }
    }
}

impl Default for IpcTrace {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for IpcTrace {
    fn drop(&mut self) {
        if self.0 != 0 {
            // SAFETY: exactly one release for our owned registration.
            unsafe {
                EventUnregister(self.0);
            }
        }
    }
}
