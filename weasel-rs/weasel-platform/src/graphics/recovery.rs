//! Explicit graphics recovery decisions. Native COM projections still need to
//! be released by the compatibility facade before Rust swaps device resources.
use super::bridge::{RecoveryPlan, RecoveryStage};
use windows::{
    Win32::Graphics::{
        Direct3D11::ID3D11Device,
        Dxgi::{DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET},
    },
    core::Interface,
};

pub fn recovery_plan(stage: RecoveryStage, hr: i32, attached: bool) -> RecoveryPlan {
    match stage {
        RecoveryStage::Refresh if hr != 0 => {
            if attached {
                RecoveryPlan::ResetAndRebuild
            } else {
                RecoveryPlan::ResetShared
            }
        }
        RecoveryStage::BeforeDraw if hr < 0 => RecoveryPlan::Rebuild,
        RecoveryStage::Resize if hr < 0 => {
            if hr == DXGI_ERROR_DEVICE_RESET.0 || hr == DXGI_ERROR_DEVICE_REMOVED.0 {
                RecoveryPlan::ResetAndRebuild
            } else {
                RecoveryPlan::Rebuild
            }
        }
        RecoveryStage::DrawEnd | RecoveryStage::Present if hr < 0 => RecoveryPlan::ResetAndRebuild,
        _ => RecoveryPlan::None,
    }
}
/// # Safety
/// A nonzero pointer is a borrowed ID3D11Device on the current UI thread.
pub unsafe fn removed_reason(address: usize) -> i32 {
    let ptr = address as *mut std::ffi::c_void;
    // SAFETY: the facade retains its COM projection through this query.
    let Some(device) = (unsafe { ID3D11Device::from_raw_borrowed(&ptr) }) else {
        return DXGI_ERROR_DEVICE_REMOVED.0;
    };
    // SAFETY: the live owned device is queried without modifying its state.
    super::code(unsafe { device.GetDeviceRemovedReason() })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery_distinguishes_stages_and_attachment() {
        let removed = DXGI_ERROR_DEVICE_REMOVED.0;
        assert_eq!(
            recovery_plan(RecoveryStage::Refresh, removed, true),
            RecoveryPlan::ResetAndRebuild
        );
        assert_eq!(
            recovery_plan(RecoveryStage::Refresh, removed, false),
            RecoveryPlan::ResetShared
        );
        assert_eq!(
            recovery_plan(RecoveryStage::BeforeDraw, removed, true),
            RecoveryPlan::Rebuild
        );
        assert_eq!(
            recovery_plan(RecoveryStage::Resize, DXGI_ERROR_DEVICE_RESET.0, true),
            RecoveryPlan::ResetAndRebuild
        );
        assert_eq!(
            recovery_plan(RecoveryStage::Resize, -1, true),
            RecoveryPlan::Rebuild
        );
        assert_eq!(
            recovery_plan(RecoveryStage::DrawBegin, -1, true),
            RecoveryPlan::None
        );
        assert_eq!(
            recovery_plan(RecoveryStage::DrawEnd, -1, true),
            RecoveryPlan::ResetAndRebuild
        );
        assert_eq!(
            recovery_plan(RecoveryStage::Present, 0, true),
            RecoveryPlan::None
        );
    }
}
