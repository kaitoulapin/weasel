//! CXX contract for the native candidate window.
use crate::window::panel::{
    PanelHost, cursor_location, icon_size, monitor_area, new_panel_host, window_dpi,
};

#[cxx::bridge(namespace = "weasel::panel")]
pub mod bridge {
    #[repr(u8)]
    enum Event {
        Refresh,
        Paint,
        RemoteFrame,
        Destroy,
        MouseMove,
        MouseWheel,
        MouseUp,
        MouseDown,
        DpiChanged,
        ClickTimer,
        AutoHideTimer,
        ClickReleased,
    }
    pub struct CursorLocation {
        pub point: PointerPoint,
        pub valid: bool,
    }
    pub struct MonitorArea {
        pub monitor: isize,
        pub work: Rect,
        pub valid: bool,
    }
    pub struct DpiInfo {
        pub x: f32,
        pub y: f32,
    }

    unsafe extern "C++" {
        include!("weasel_layout_bridge.h");
        #[namespace = "weasel::layout_data"]
        type Rect = weasel_core::candidate::layout::Rect;
        #[namespace = "weasel::layout_data"]
        type Extent = weasel_core::candidate::layout::Extent;
        #[namespace = "weasel::layout_data"]
        type PointerPoint = weasel_core::candidate::frame::PointerPoint;
        #[cfg(feature = "native-bridge")]
        include!("panel_dispatch.h");
        #[cfg(feature = "native-bridge")]
        type PanelDispatch;
        #[cfg(feature = "native-bridge")]
        fn dispatch(self: &PanelDispatch, event: Event, hwnd: isize, wparam: usize, lparam: isize);
    }
    extern "Rust" {
        fn cursor_location() -> CursorLocation;
        fn icon_size() -> i32;
        fn monitor_area(position: Rect) -> MonitorArea;
        fn window_dpi(hwnd: isize) -> DpiInfo;
        fn client_rect(self: &PanelHost) -> Rect;
        fn window_rect(self: &PanelHost) -> Rect;
        fn screen_point(self: &PanelHost, point: PointerPoint) -> PointerPoint;
        fn reposition_preview(self: &PanelHost, parent: isize, size: Extent) -> bool;
        fn begin_drag(self: &PanelHost) -> bool;
        fn move_drag(self: &PanelHost);
        fn end_drag(self: &PanelHost) -> bool;
        fn apply_dpi_rect(self: &PanelHost, rect: Rect);
        fn capture_rect(self: &PanelHost, rect: Rect) -> bool;

        type PanelHost;
        fn new_panel_host() -> Box<PanelHost>;
        #[cfg(feature = "native-bridge")]
        fn create(
            self: &PanelHost,
            parent: isize,
            preview: bool,
            dispatch: SharedPtr<PanelDispatch>,
        ) -> bool;
        fn destroy(self: &PanelHost);
        fn hwnd(self: &PanelHost) -> isize;
        fn is_window(self: &PanelHost) -> bool;
        fn show(self: &PanelHost, command: i32);
        fn invalidate(self: &PanelHost);
        fn request_refresh(self: &PanelHost);
        fn arm_click(self: &PanelHost, milliseconds: u32);
        fn cancel_click(self: &PanelHost);
        fn arm_auto_hide(self: &PanelHost, milliseconds: u32);
        fn counting_down(self: &PanelHost) -> bool;
        fn clear_timers(self: &PanelHost);
        fn resize(self: &PanelHost, width: i32, height: i32) -> bool;
        fn place(self: &PanelHost, x: i32, y: i32, preview: bool) -> bool;
    }
}
