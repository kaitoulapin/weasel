use std::slice;

use crate::deployer::ipc::MaintenanceClient;

#[unsafe(no_mangle)]
unsafe extern "C" fn weasel_deployer_ipc_connect(
    name: *const u16,
    len: usize,
) -> *mut MaintenanceClient {
    if name.is_null() || len == 0 {
        return std::ptr::null_mut();
    }
    // SAFETY: the C++ caller lends len initialized UTF-16 units from its
    // std::wstring for this call, excluding the terminating NUL.
    let name = unsafe { slice::from_raw_parts(name, len) };
    MaintenanceClient::connect(name)
        .map(|client| Box::into_raw(Box::new(client)))
        .unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn weasel_deployer_ipc_send(client: *mut MaintenanceClient, command: u32) {
    // SAFETY: the C++ owner provides exclusive access to a live client.
    if let Some(client) = unsafe { client.as_mut() } {
        // Maintenance notifications remain best effort, like the C++ client.
        let _ = client.send(command);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn weasel_deployer_ipc_close(client: *mut MaintenanceClient) {
    if !client.is_null() {
        // SAFETY: the unique C++ owner releases this Box exactly once.
        drop(unsafe { Box::from_raw(client) });
    }
}
