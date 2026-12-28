//! Decorative motion. GPUI owns scheduling, timing and spring retargeting;
//! the OS accessibility preference is the single switch for all windows.
use gpui::{
    Animation, AnimationExt, AnyElement, App, Div, Pixels, SpringAnimation, SpringConfig,
    prelude::*, px,
};
use std::time::Duration;
use windows::{
    Foundation::TypedEventHandler,
    UI::ViewManagement::{UISettings, UISettingsAnimationsEnabledChangedEventArgs},
};

const PAGE_MS: u64 = 220;
const FLYOUT_MS: u64 = 150;
const NAV_SPRING: SpringConfig = SpringConfig::new(1296.0, 72.0, 1.0);
const SWITCH_SPRING: SpringConfig = SpringConfig::new(1600.0, 80.0, 1.0);

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Default to reduced motion if Windows cannot report the preference.
struct SystemMotion {
    settings: UISettings,
    token: Option<i64>,
}

impl SystemMotion {
    fn reduce(&self) -> bool {
        !self.settings.AnimationsEnabled().unwrap_or(false)
    }
}

impl Drop for SystemMotion {
    fn drop(&mut self) {
        if let Some(token) = self.token {
            let _ = self.settings.RemoveAnimationsEnabledChanged(token);
        }
    }
}

/// Subscribe once per application, not once per control or animation frame.
pub(crate) fn follow_system(cx: &mut App) {
    let Ok(settings) = UISettings::new() else {
        cx.set_reduce_motion(true);
        return;
    };
    let (sender, receiver) = async_channel::bounded::<()>(1);
    let token = settings
        .AnimationsEnabledChanged(&TypedEventHandler::<
            UISettings,
            UISettingsAnimationsEnabledChangedEventArgs,
        >::new(move |_, _| {
            let _ = sender.try_send(());
            Ok(())
        }))
        .ok();
    let watch = SystemMotion { settings, token };
    cx.set_reduce_motion(watch.reduce());
    if token.is_some() {
        cx.spawn(async move |cx| {
            while receiver.recv().await.is_ok() {
                cx.update(|cx| cx.set_reduce_motion(watch.reduce()));
            }
        })
        .detach();
    }
}

/// Only mount a new entrance when navigation changes, not when data refreshes.
pub(crate) fn page_entrance(frame: Div, generation: u64) -> AnyElement {
    if generation == 0 {
        return frame.into_any_element();
    }
    frame
        .with_animation(
            ("page-entrance", generation),
            Animation::new(Duration::from_millis(PAGE_MS)).with_easing(ease_out),
            |frame, t| {
                frame
                    .relative()
                    .left(px(12.0 * (1.0 - t)))
                    .opacity(0.45 + 0.55 * t)
            },
        )
        .into_any_element()
}

/// A flyout retains its normal measured size and anchor. Closing removes its
/// hit targets immediately; only the entrance is decorative.
pub(crate) fn flyout_entrance(
    menu: impl IntoElement + 'static,
    id: &'static str,
    generation: u64,
) -> AnyElement {
    gpui::div()
        .child(menu)
        .with_animation(
            format!("{id}-entrance-{generation}"),
            Animation::new(Duration::from_millis(FLYOUT_MS)).with_easing(ease_out),
            |menu, t| {
                menu.relative()
                    .top(px(-5.0 * (1.0 - t)))
                    .opacity(0.55 + 0.45 * t)
            },
        )
        .into_any_element()
}

/// Stable element IDs preserve velocity across interrupted navigation.
pub(crate) fn navigation_spring(target: Pixels) -> SpringAnimation<Pixels> {
    SpringAnimation::new(NAV_SPRING)
        .to(target)
        .with_epsilon(0.5)
}

pub(crate) fn switch_spring(target: Pixels) -> SpringAnimation<Pixels> {
    SpringAnimation::new(SWITCH_SPRING)
        .to(target)
        .with_epsilon(0.25)
}

/// The switch keeps its original 40x20 track and fixed 12px thumb.
pub(crate) fn thumb_offset(checked: Option<bool>) -> Pixels {
    px(match checked {
        Some(false) => 0.0,
        None => 10.0,
        Some(true) => 20.0,
    })
}

pub(crate) const NAV_ROW_HEIGHT: f32 = 36.0;
pub(crate) const NAV_ROW_GAP: f32 = 4.0;
pub(crate) const NAV_MARK_HEIGHT: f32 = 16.0;

pub(crate) fn navigation_offset(index: usize) -> Pixels {
    px(index as f32 * (NAV_ROW_HEIGHT + NAV_ROW_GAP) + (NAV_ROW_HEIGHT - NAV_MARK_HEIGHT) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::SpringState;

    #[test]
    fn entrance_curve_has_exact_endpoints_and_no_overshoot() {
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
        let mut previous = 0.0;
        for step in 1..=100 {
            let t = ease_out(step as f32 / 100.0);
            assert!((previous..=1.0).contains(&t));
            previous = t;
        }
    }

    #[test]
    fn thumb_and_navigation_match_existing_control_geometry() {
        assert_eq!(thumb_offset(Some(false)), px(0.0));
        assert_eq!(thumb_offset(None), px(10.0));
        assert_eq!(thumb_offset(Some(true)), px(20.0));
        assert_eq!(navigation_offset(0), px(10.0));
        assert_eq!(navigation_offset(4), px(170.0));
    }

    #[test]
    fn motion_springs_settle_without_overshoot_and_retarget_continuously() {
        for (config, target, epsilon) in [(NAV_SPRING, 200.0, 0.5), (SWITCH_SPRING, 20.0, 0.25)] {
            let mut state = SpringState {
                position: 0.0,
                velocity: 0.0,
            };
            for _ in 0..40 {
                let next = config.step(state, target, 0.01);
                assert!(next.position >= state.position && next.position <= target + 0.001);
                state = next;
            }
            assert!(config.is_settled(state, target, epsilon));
            let turned = config.step(state, 0.0, 0.01);
            assert!(turned.position < state.position && turned.position > 0.0);
        }
    }
}
