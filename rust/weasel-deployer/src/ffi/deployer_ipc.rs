use std::slice;

use crate::deployer::maintenance::Maintenance;

// status: -1 = OS failure, 0 = another deployer is active, 1 = acquired.
#[unsafe(no_mangle)]
unsafe extern "C" fn weasel_deployer_maintenance_acquire(
    name: *const u16,
    len: usize,
    status: *mut i32,
) -> *mut Maintenance {
    // SAFETY: the C++ caller provides an exclusive writable status pointer.
    let Some(status) = (unsafe { status.as_mut() }) else {
        return std::ptr::null_mut();
    };
    *status = -1;
    if name.is_null() || len == 0 {
        return std::ptr::null_mut();
    }
    // SAFETY: C++ borrows its std::wstring for this synchronous call.
    let name = unsafe { slice::from_raw_parts(name, len) };
    match Maintenance::acquire(name.to_vec()) {
        Ok(Some(maintenance)) => {
            *status = 1;
            Box::into_raw(Box::new(maintenance))
        }
        Ok(None) => {
            *status = 0;
            std::ptr::null_mut()
        }
        Err(_) => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn weasel_deployer_maintenance_begin(maintenance: *mut Maintenance) {
    // SAFETY: the C++ owner supplies a live, uniquely borrowed handle.
    if let Some(maintenance) = unsafe { maintenance.as_mut() } {
        // The legacy entry points kept working if the server was absent.
        let _ = maintenance.enter(false);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn weasel_deployer_maintenance_close(maintenance: *mut Maintenance) {
    if !maintenance.is_null() {
        // SAFETY: the unique C++ owner drops the handle exactly once.
        drop(unsafe { Box::from_raw(maintenance) });
    }
}
