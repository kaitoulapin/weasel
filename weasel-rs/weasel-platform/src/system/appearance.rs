//! System appearance and accessibility preferences, independent of a UI toolkit.
//! Subscriptions are owned on the creating UI thread; callbacks only enqueue
//! a coalesced notification, and the caller rereads state on that thread.
#![forbid(unsafe_code)]
use windows::{
    Foundation::TypedEventHandler,
    UI::{
        Color,
        ViewManagement::{
            AccessibilitySettings, UIColorType, UIElementType, UISettings,
            UISettingsAnimationsEnabledChangedEventArgs,
        },
    },
};

/// An opaque system RGB color, with no UI-framework representation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl Rgb {
    pub fn rgb24(self) -> u32 {
        u32::from_be_bytes([0, self.red, self.green, self.blue])
    }
}

fn opaque_rgb(color: Color) -> Rgb {
    Rgb {
        red: color.R,
        green: color.G,
        blue: color.B,
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
pub struct SystemColors {
    // Variant preference order for the light and dark application themes.
    pub light: [Option<Rgb>; 3],
    pub dark: [Option<Rgb>; 3],
    pub accent: Option<Rgb>,
    pub foreground: Option<Rgb>,
    pub background: Option<Rgb>,
    pub contrast: Option<ContrastColors>,
}

#[derive(Clone, Copy, PartialEq)]
pub struct ContrastColors {
    pub background: Rgb,
    pub foreground: Rgb,
    pub highlight: Rgb,
    pub highlight_text: Rgb,
    pub disabled_text: Rgb,
}

impl SystemColors {
    fn read(settings: &UISettings, accessibility: Option<&AccessibilitySettings>) -> Self {
        let accent = |kind| settings.GetColorValue(kind).ok().map(opaque_rgb);
        let contrast = accessibility
            .filter(|settings| settings.HighContrast().unwrap_or(false))
            .and_then(|_| {
                let color = |kind| settings.UIElementColor(kind).ok().map(opaque_rgb);
                Some(ContrastColors {
                    background: color(UIElementType::Window)?,
                    foreground: color(UIElementType::WindowText)?,
                    highlight: color(UIElementType::Highlight)?,
                    highlight_text: color(UIElementType::HighlightText)?,
                    disabled_text: color(UIElementType::GrayText)
                        .or_else(|| color(UIElementType::WindowText))?,
                })
            });
        Self {
            light: [
                UIColorType::AccentDark1,
                UIColorType::AccentDark2,
                UIColorType::AccentDark3,
            ]
            .map(accent),
            dark: [
                UIColorType::AccentLight2,
                UIColorType::AccentLight1,
                UIColorType::AccentLight3,
            ]
            .map(accent),
            accent: accent(UIColorType::Accent),
            foreground: accent(UIColorType::Foreground),
            background: accent(UIColorType::Background),
            contrast,
        }
    }
}

pub struct ColorWatch {
    settings: UISettings,
    accessibility: Option<AccessibilitySettings>,
    color_token: Option<i64>,
    contrast_token: Option<i64>,
}

impl ColorWatch {
    pub fn new() -> Option<(Self, async_channel::Receiver<()>)> {
        let settings = UISettings::new().ok()?;
        let accessibility = AccessibilitySettings::new().ok();
        // WinRT can call from a different thread. Coalesce bursts and let the application
        // read the latest palette and repaint on its own UI thread.
        let (sender, receiver) = async_channel::bounded(1);
        let colors = sender.clone();
        let color_token = settings
            .ColorValuesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = colors.try_send(());
                Ok(())
            }))
            .ok();
        let contrast_token = accessibility.as_ref().and_then(|settings| {
            settings
                .HighContrastChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = sender.try_send(());
                    Ok(())
                }))
                .ok()
        });
        Some((
            Self {
                settings,
                accessibility,
                color_token,
                contrast_token,
            },
            receiver,
        ))
    }

    pub fn read(&self) -> SystemColors {
        SystemColors::read(&self.settings, self.accessibility.as_ref())
    }
}

impl Drop for ColorWatch {
    fn drop(&mut self) {
        if let Some(token) = self.color_token {
            let _ = self.settings.RemoveColorValuesChanged(token);
        }
        if let (Some(settings), Some(token)) = (&self.accessibility, self.contrast_token) {
            let _ = settings.RemoveHighContrastChanged(token);
        }
    }
}

/// Default to reduced motion if Windows cannot report the preference.
pub struct MotionWatch {
    settings: UISettings,
    token: Option<i64>,
}

impl MotionWatch {
    pub fn new() -> Option<(Self, async_channel::Receiver<()>)> {
        let settings = UISettings::new().ok()?;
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
        Some((Self { settings, token }, receiver))
    }

    pub fn subscribed(&self) -> bool {
        self.token.is_some()
    }

    pub fn reduce(&self) -> bool {
        !self.settings.AnimationsEnabled().unwrap_or(false)
    }
}

impl Drop for MotionWatch {
    fn drop(&mut self) {
        if let Some(token) = self.token {
            let _ = self.settings.RemoveAnimationsEnabledChanged(token);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb24_preserves_system_color_channels_and_ignores_alpha() {
        let color = opaque_rgb(Color {
            A: 0x12,
            R: 0x34,
            G: 0x56,
            B: 0x78,
        });
        assert_eq!(
            color,
            Rgb {
                red: 0x34,
                green: 0x56,
                blue: 0x78
            }
        );
        assert_eq!(color.rgb24(), 0x345678);
    }
}
