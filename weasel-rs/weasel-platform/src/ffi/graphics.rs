//! CXX contract for native graphics callers.
use crate::graphics::{
    ExternalPresenter, SharedGraphics, TextGraphics, WindowGraphics, create_path,
    highlight_overflow, independent_remote_mode, line_metrics, new_external_presenter,
    new_shared_graphics, new_text_graphics, new_window_graphics, recovery_plan, removed_reason,
    renderer_owned_mode, set_vello_requested, strict_remote_mode,
};

#[cfg(feature = "native-bridge")]
use crate::graphics::tip::{TipGraphics, drain_tip_deferred, new_tip_graphics, reset_tip_shared};

#[cxx::bridge(namespace = "weasel::graphics")]
pub mod bridge {
    #[derive(Default)]
    pub struct SharedHandles {
        pub direct3d: usize,
        pub dxgi_device: usize,
        pub dxgi_factory: usize,
        pub d2d_factory: usize,
        pub d2d_device: usize,
        pub composition: usize,
        pub write_factory: usize,
        pub imaging_factory: usize,
    }

    #[derive(Default)]
    pub struct WindowHandles {
        pub context: usize,
        pub swap_chain: usize,
        pub surface: usize,
        pub bitmap: usize,
        pub target: usize,
        pub visual: usize,
        pub brush: usize,
    }

    #[derive(Default)]
    pub struct LayoutSettings {
        pub work_area: Rect,
        pub factory: usize,
        pub dpi_font: f32,
        pub dpi_layout: f32,
        pub icon_size: i32,
    }
    #[derive(Default)]
    pub struct ActiveFontHandles {
        pub preedit: usize,
        pub candidate: usize,
        pub label: usize,
        pub comment: usize,
    }
    pub struct RenderInputs {
        pub preedit: usize,
        pub candidate: usize,
        pub label: usize,
        pub comment: usize,
        pub shadow_x: i32,
        pub shadow_y: i32,
        pub blur_radius: f32,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum RenderStage {
        Begin,
        End,
        Present,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum RecoveryStage {
        Refresh,
        BeforeDraw,
        Resize,
        DrawBegin,
        DrawEnd,
        Present,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum RecoveryPlan {
        None,
        Rebuild,
        ResetShared,
        ResetAndRebuild,
    }
    pub struct RenderOutcome {
        pub hr: i32,
        pub stage: RenderStage,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum RemoteFrameState {
        Inactive,
        Pending,
        Ready,
        Failed,
    }

    #[derive(Clone, Copy)]
    pub struct RemoteDrawRequest {
        pub hwnd: isize,
        pub anchor: Rect,
        pub work: Rect,
        pub dpi: u32,
        pub mode: u8,
        pub reversed: bool,
        pub hover: i32,
        pub bar_scale: f32,
        pub highlighted_override: i32,
    }
    pub struct ExternalDrawRequest {
        pub hwnd: isize,
        pub anchor: Rect,
        pub work: Rect,
        pub dpi: u32,
        pub mode: u8,
    }
    pub struct ExternalAction {
        pub action: CandidateAction,
        pub index: usize,
    }
    pub struct FillSettings {
        pub radius: f32,
        pub shadow: bool,
        pub shadow_x: i32,
        pub shadow_y: i32,
        pub blur_radius: f32,
    }
    pub struct FontMapping {
        pub family: Vec<u16>,
        pub first: u32,
        pub last: u32,
    }
    pub struct FontDefinition {
        pub weight: i32,
        pub style: i32,
        pub stretch: i32,
        pub mappings: Vec<FontMapping>,
    }
    pub struct FontSettings {
        pub dpi_scale: f32,
        pub linespacing: i32,
        pub baseline: i32,
        pub vertical: bool,
        pub left_to_right: bool,
        pub automatic: bool,
    }
    pub struct TextMeasureSettings {
        pub max_width: i32,
        pub max_height: i32,
        pub horizontal: bool,
        pub vertical: bool,
        pub left_to_right: bool,
        pub automatic: bool,
    }
    #[derive(Default)]
    pub struct TextMeasure {
        pub width: i32,
        pub height: i32,
        pub hr: i32,
    }
    pub struct LayoutHandle {
        pub address: usize,
        pub hr: i32,
    }
    pub struct LineMetrics {
        pub height: i32,
        pub baseline: i32,
    }

    unsafe extern "C++" {
        #[cfg(feature = "native-bridge")]
        include!("loader_lock.h");
        #[cfg(feature = "native-bridge")]
        fn loader_lock_held() -> bool;
        include!("weasel_layout_bridge.h");
        #[namespace = "weasel::layout_data"]
        type Rect = weasel_core::candidate::layout::Rect;
        #[namespace = "weasel::layout_data"]
        type Corners = weasel_core::candidate::path::Corners;
        #[namespace = "weasel::layout_data"]
        type TextDirection = weasel_core::candidate::scene::TextDirection;
        #[namespace = "weasel::layout_data"]
        type RenderScene = weasel_core::candidate::scene::RenderScene;
        #[namespace = "weasel::style_data"]
        type Style = weasel_core::Style;
        #[namespace = "weasel::layout_data"]
        type FrameContent = weasel_core::candidate::frame::FrameContent;
        #[namespace = "weasel::layout_data"]
        type CandidateAction = weasel_core::candidate::frame::CandidateAction;
        #[namespace = "weasel::layout_data"]
        type CandidateFrame = weasel_core::candidate::frame::CandidateFrame;
        #[namespace = "weasel::layout_data"]
        type FrameStatus = weasel_core::candidate::frame::FrameStatus;
        #[namespace = "weasel::layout_data"]
        type FrameLayout = weasel_core::candidate::frame::FrameLayout;
        #[namespace = "weasel::layout_data"]
        type FontSizes = weasel_core::candidate::chrome::FontSizes;
    }

    #[cfg(feature = "native-bridge")]
    extern "Rust" {
        type TipGraphics;
        fn new_tip_graphics() -> Box<TipGraphics>;
        fn reset_tip_shared();
        fn drain_tip_deferred();
        fn ready(self: &TipGraphics) -> bool;
        fn has_font(self: &TipGraphics) -> bool;
        fn dpi_scale(self: &TipGraphics) -> f32;
        fn set_style(self: &mut TipGraphics, style: &Style);
        fn attach(self: &mut TipGraphics, hwnd: isize) -> bool;
        fn configure(self: &mut TipGraphics);
        fn release_window(self: &mut TipGraphics);
        fn recover(self: &mut TipGraphics, stage: RecoveryStage, hr: i32);
        fn resize(self: &mut TipGraphics, width: i32, height: i32) -> bool;
        fn build_layout(
            self: &mut TipGraphics,
            content: &FrameContent,
            status: &FrameStatus,
            style: &Style,
            area: Rect,
        ) -> FrameLayout;
        fn draw_frame(
            self: &mut TipGraphics,
            frame: &CandidateFrame,
            reversed: bool,
            hover: i32,
            bar: f32,
            highlighted_override: i32,
        ) -> bool;
    }

    extern "Rust" {
        fn set_vello_requested(enabled: bool, gpu_backend: &str);
        fn recovery_plan(stage: RecoveryStage, hr: i32, attached: bool) -> RecoveryPlan;
        unsafe fn removed_reason(address: usize) -> i32;
        unsafe fn highlight_overflow(
            address: usize,
            background: Rect,
            highlight: Rect,
            background_radius: i32,
            highlight_radius: i32,
        ) -> bool;
        unsafe fn create_path(
            address: usize,
            rect: Rect,
            radius: f32,
            corners: Corners,
        ) -> LayoutHandle;
        fn begin_draw(self: &WindowGraphics) -> bool;
        fn end_draw(self: &WindowGraphics) -> i32;
        fn present(self: &WindowGraphics) -> i32;
        unsafe fn draw_scene(
            self: &mut WindowGraphics,
            text: &TextGraphics,
            scene: &RenderScene,
            style: &Style,
            inputs: &RenderInputs,
        ) -> RenderOutcome;
        fn draw_icon(self: &mut WindowGraphics, icon: isize, rect: Rect) -> i32;
        type TextGraphics;
        fn new_text_graphics() -> Box<TextGraphics>;
        fn set_factory(self: &mut TextGraphics, shared: &SharedGraphics);
        fn clear_cache(self: &mut TextGraphics);
        fn configure_fonts(
            self: &mut TextGraphics,
            font_style: &Style,
            device_style: &Style,
            points: FontSizes,
            dpi_font: f32,
        );
        fn active_handles(self: &TextGraphics) -> ActiveFontHandles;
        unsafe fn column_floor(
            self: &mut TextGraphics,
            address: usize,
            comment: bool,
            settings: &TextMeasureSettings,
        ) -> i32;
        unsafe fn build_layout(
            self: &mut TextGraphics,
            content: &FrameContent,
            status: &FrameStatus,
            style: &Style,
            device_style: &Style,
            settings: &LayoutSettings,
        ) -> FrameLayout;
        unsafe fn layout(
            self: &TextGraphics,
            address: usize,
            text: &[u16],
            width: f32,
            height: f32,
        ) -> LayoutHandle;
        unsafe fn measure(
            self: &TextGraphics,
            address: usize,
            text: &[u16],
            settings: &TextMeasureSettings,
        ) -> TextMeasure;
        fn line_metrics(font_size: f32, linespacing: i32, baseline: i32) -> LineMetrics;

        fn prepare_remote_frame(
            self: &mut WindowGraphics,
            frame: &CandidateFrame,
            request: RemoteDrawRequest,
        ) -> RemoteFrameState;
        fn remote_frame(
            self: &mut WindowGraphics,
            frame: &CandidateFrame,
            request: RemoteDrawRequest,
        ) -> bool;
        fn remote_hide(self: &mut WindowGraphics);
        fn remote_retains_frame(self: &WindowGraphics, mode: u8) -> bool;
        fn strict_remote_mode(mode: u8) -> bool;
        fn independent_remote_mode(mode: u8) -> bool;
        fn remote_clear(self: &mut WindowGraphics);
        type ExternalPresenter;
        fn new_external_presenter() -> Box<ExternalPresenter>;
        fn renderer_owned_mode(mode: u8) -> bool;
        fn submit(
            self: &mut ExternalPresenter,
            content: &FrameContent,
            status: &FrameStatus,
            style: &Style,
            request: ExternalDrawRequest,
        ) -> bool;
        fn hide(self: &mut ExternalPresenter);
        fn shown(self: &ExternalPresenter) -> bool;
        fn reversed(self: &ExternalPresenter) -> bool;
        fn take_action(self: &mut ExternalPresenter) -> ExternalAction;
        type SharedGraphics;
        type WindowGraphics;
        fn new_shared_graphics() -> Box<SharedGraphics>;
        fn ensure(self: &mut SharedGraphics) -> i32;
        fn reset(self: &mut SharedGraphics);
        fn handles(self: &SharedGraphics) -> SharedHandles;
        fn new_window_graphics() -> Box<WindowGraphics>;
        fn rebuild(
            self: &mut WindowGraphics,
            shared: &SharedGraphics,
            hwnd: isize,
            width: u32,
            height: u32,
            antialias: i32,
        ) -> i32;
        fn resize(self: &mut WindowGraphics, width: u32, height: u32) -> i32;
        fn clear(self: &mut WindowGraphics);
        fn handles(self: &WindowGraphics) -> WindowHandles;
    }
}
