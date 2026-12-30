#[cxx::bridge(namespace = "weasel::ipc_data")]
mod ffi {
    extern "Rust" {
        type SessionClient;
        fn new_session_client(name: &[u16], app: &[u16]) -> Box<SessionClient>;
        fn connect(self: &mut SessionClient) -> bool;
        fn disconnect(self: &mut SessionClient);
        fn has_session(self: &SessionClient) -> bool;
        fn last_transport_error(self: &SessionClient) -> u32;
        fn abandon_input(self: &mut SessionClient);
        fn start_session(self: &mut SessionClient);
        fn end_session(self: &mut SessionClient);
        fn echo(self: &mut SessionClient) -> bool;
        fn process_key(self: &mut SessionClient, key: u32) -> bool;
        fn commit_composition(self: &mut SessionClient) -> bool;
        fn clear_composition(self: &mut SessionClient) -> bool;
        fn select_candidate(self: &mut SessionClient, index: u32) -> bool;
        fn highlight_candidate(self: &mut SessionClient, index: u32) -> bool;
        fn change_page(self: &mut SessionClient, backward: bool) -> bool;
        fn update_position(self: &mut SessionClient, left: i32, top: i32, bottom: i32);
        fn focus_in(self: &mut SessionClient);
        fn focus_out(self: &mut SessionClient);
        fn tray_command(self: &mut SessionClient, menu_id: u32);
        fn shutdown_server(self: &mut SessionClient);
        fn start_maintenance(self: &mut SessionClient);
        fn end_maintenance(self: &mut SessionClient);
        fn response(self: &SessionClient) -> &[u16];
    }
}
use crate::client::SessionClient;

fn new_session_client(name: &[u16], app: &[u16]) -> Box<SessionClient> {
    Box::new(SessionClient::new(name, app))
}
