use gpui::{Rgba, WindowAppearance, rgb, rgba};
use windows::{
    Foundation::TypedEventHandler,
    UI::{
        Color,
        ViewManagement::{AccessibilitySettings, UIColorType, UIElementType, UISettings},
    },
};

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct SystemColors {
    // Variant preference order for the light and dark application themes.
    light: [Option<Rgba>; 3],
    dark: [Option<Rgba>; 3],
    accent: Option<Rgba>,
    foreground: Option<Rgba>,
    background: Option<Rgba>,
    contrast: Option<ContrastColors>,
}

#[derive(Clone, Copy, PartialEq)]
struct ContrastColors {
    background: Rgba,
    foreground: Rgba,
    highlight: Rgba,
    highlight_text: Rgba,
    disabled_text: Rgba,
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

    /// Exact system-token color for the editor swatches, independent of the
    /// application theme's preferred accent shade and contrast adjustments.
    pub(crate) fn theme_color(self, token: &str) -> Option<Rgba> {
        match token {
            "system.accent" => self.accent,
            "system.accent_light1" => self.dark[1],
            "system.accent_light2" => self.dark[0],
            "system.accent_light3" => self.dark[2],
            "system.accent_dark1" => self.light[0],
            "system.accent_dark2" => self.light[1],
            "system.accent_dark3" => self.light[2],
            "system.foreground" => self.foreground,
            "system.background" => self.background,
            _ => None,
        }
    }

    pub(crate) fn high_contrast(self) -> bool {
        self.contrast.is_some()
    }
}

fn opaque_rgb(color: Color) -> Rgba {
    rgb(u32::from_be_bytes([0, color.R, color.G, color.B]))
}

pub(crate) struct ColorWatch {
    settings: UISettings,
    accessibility: Option<AccessibilitySettings>,
    color_token: Option<i64>,
    contrast_token: Option<i64>,
}

impl ColorWatch {
    pub(crate) fn new() -> Option<(Self, async_channel::Receiver<()>)> {
        let settings = UISettings::new().ok()?;
        let accessibility = AccessibilitySettings::new().ok();
        // WinRT can call from a different thread. Coalesce bursts and let GPUI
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

    pub(crate) fn read(&self) -> SystemColors {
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

/// Resolved brushes for a selectable card in a list/details layout.
pub(crate) struct ListCardColors {
    pub(crate) background: Rgba,
    pub(crate) pointer_over: Rgba,
    pub(crate) pressed: Rgba,
    pub(crate) foreground: Rgba,
    pub(crate) secondary_text: Rgba,
    pub(crate) error: Rgba,
    pub(crate) indicator: Rgba,
}

pub(crate) struct Palette {
    high_contrast: bool,
    pub(crate) background: Rgba,
    pub(crate) surface: Rgba,
    pub(crate) card_fill: Rgba,
    pub(crate) nav_subtle: Rgba,
    pub(crate) nav_subtler: Rgba,
    pub(crate) hover: Rgba,
    pub(crate) outline: Rgba,
    pub(crate) fg: Rgba,
    pub(crate) muted: Rgba,
    pub(crate) disabled_text: Rgba,
    pub(crate) disabled_fill: Rgba,
    pub(crate) disabled_outline: Rgba,
    pub(crate) accent: Rgba,
    pub(crate) selection: Rgba,
    pub(crate) on_accent: Rgba,
    pub(crate) accent_text: Rgba,
    pub(crate) error: Rgba,
}

impl Palette {
    /// Use the WinUI ListView state brushes over the opaque card surface
    /// rather than replacing the card with a translucent navigation row.
    pub(crate) fn list_card(&self, selected: bool) -> ListCardColors {
        if self.high_contrast {
            let background = if selected {
                self.accent
            } else {
                self.card_fill
            };
            let foreground = if selected { self.on_accent } else { self.fg };
            // Keep the highlight/text pair readable even when pointer state changes.
            return ListCardColors {
                background,
                pointer_over: background,
                pressed: background,
                foreground,
                secondary_text: foreground,
                error: foreground,
                indicator: self.on_accent,
            };
        }

        let secondary = composite_over(self.nav_subtle, self.card_fill);
        let tertiary = composite_over(self.nav_subtler, self.card_fill);
        ListCardColors {
            background: if selected { secondary } else { self.card_fill },
            pointer_over: if selected { tertiary } else { secondary },
            pressed: if selected { secondary } else { tertiary },
            foreground: self.fg,
            secondary_text: self.muted,
            error: self.error,
            indicator: self.selection,
        }
    }

    pub(crate) fn new(appearance: WindowAppearance, system: SystemColors) -> Self {
        if let Some(c) = system.contrast {
            return Self {
                high_contrast: true,
                background: c.background,
                surface: c.background,
                card_fill: c.background,
                nav_subtle: rgba(0),
                nav_subtler: rgba(0),
                hover: c.background,
                outline: c.foreground,
                fg: c.foreground,
                muted: c.foreground,
                disabled_text: c.disabled_text,
                disabled_fill: c.background,
                disabled_outline: c.disabled_text,
                accent: c.highlight,
                selection: c.highlight,
                on_accent: c.highlight_text,
                accent_text: c.foreground,
                error: c.foreground,
            };
        }

        let dark = matches!(
            appearance,
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let [
            background,
            surface,
            hover,
            outline,
            fg,
            muted,
            default_accent,
            error,
        ] = if dark {
            [
                0x202020, 0x2b2b2b, 0x363636, 0x444444, 0xf5f5f5, 0xbcbcbc, 0x60cdff, 0xffa0a1,
            ]
        } else {
            [
                0xf3f3f3, 0xffffff, 0xe9eff5, 0xdcdcdc, 0x1b1b1b, 0x535353, 0x005fb8, 0xa4262c,
            ]
        }
        .map(rgb);

        // Keep the Windows Settings shade if it contrasts with both cards
        // and the selected navigation row. Some user palettes need another shade.
        let candidates = if dark { system.dark } else { system.light };
        // WinUI's NavigationView uses SubtleFillColorSecondary and
        // SubtleFillColorTertiary over the actual backdrop, not solid greys.
        let (nav_subtle, nav_subtler) = if dark {
            (rgba(0xffffff0f), rgba(0xffffff0a))
        } else {
            (rgba(0x00000009), rgba(0x00000006))
        };
        let selection = candidates[0].unwrap_or(default_accent);
        let accent = candidates
            .into_iter()
            .flatten()
            .find(|color| {
                [surface, hover]
                    .into_iter()
                    .all(|bg| contrast(*color, bg) >= 3.0)
            })
            .unwrap_or(default_accent);
        let black = rgb(0);
        let white = rgb(0xffffff);
        let on_accent = if contrast(accent, black) >= contrast(accent, white) {
            black
        } else {
            white
        };
        let accent_text = if contrast(accent, surface) >= 4.5 {
            accent
        } else {
            fg
        };

        // Disabled controls have their own neutral brushes rather than using
        // secondary text on the normal control surface.
        let [disabled_text, disabled_fill, disabled_outline] = if dark {
            [0x777777, 0x303030, 0x404040]
        } else {
            [0x9c9c9c, 0xf1f1f1, 0xe1e1e1]
        }
        .map(rgb);

        Self {
            high_contrast: false,
            background,
            surface,
            card_fill: surface,
            nav_subtle,
            nav_subtler,
            hover,
            outline,
            fg,
            muted,
            disabled_text,
            disabled_fill,
            disabled_outline,
            accent,
            selection,
            on_accent,
            accent_text,
            error,
        }
    }
}

/// Source-over composition onto an opaque card. GPUI's background brush
/// replaces the original fill, so blend the neutral overlay explicitly.
fn composite_over(overlay: Rgba, base: Rgba) -> Rgba {
    let blend = |source, destination| source * overlay.a + destination * (1.0 - overlay.a);
    Rgba {
        r: blend(overlay.r, base.r),
        g: blend(overlay.g, base.g),
        b: blend(overlay.b, base.b),
        a: 1.0,
    }
}

fn contrast(a: Rgba, b: Rgba) -> f32 {
    fn luminance(c: Rgba) -> f32 {
        fn linear(v: f32) -> f32 {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
    }
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_system_shades_in_the_matching_appearance() {
        let light = rgb(0x009faa);
        let dark = rgb(0x29f7ff);
        let system = SystemColors {
            light: [Some(light), None, None],
            dark: [Some(dark), None, None],
            ..SystemColors::default()
        };
        assert_eq!(
            Palette::new(WindowAppearance::Light, system).selection,
            light
        );
        assert_eq!(Palette::new(WindowAppearance::Dark, system).selection, dark);
    }

    #[test]
    fn system_swatch_tokens_match_their_exact_windows_shades() {
        let colors = SystemColors {
            light: [
                Some(rgb(0x444444)),
                Some(rgb(0x555555)),
                Some(rgb(0x666666)),
            ],
            dark: [
                Some(rgb(0x222222)),
                Some(rgb(0x111111)),
                Some(rgb(0x333333)),
            ],
            accent: Some(rgb(0xaaaaaa)),
            foreground: Some(rgb(0x000000)),
            background: Some(rgb(0xffffff)),
            contrast: None,
        };
        let expected = [
            0xaaaaaa, 0x111111, 0x222222, 0x333333, 0x444444, 0x555555, 0x666666, 0x000000,
            0xffffff,
        ];
        for (token, color) in weasel_config::SYSTEM_COLORS.into_iter().zip(expected) {
            assert_eq!(colors.theme_color(token), Some(rgb(color)));
        }
        assert_eq!(colors.theme_color("unknown"), None);
        assert_eq!(SystemColors::default().theme_color("system.accent"), None);
    }

    #[test]
    fn picks_a_readable_shade_and_button_text() {
        let system = SystemColors {
            light: [Some(rgb(0xffffff)), Some(rgb(0x116677)), None],
            ..SystemColors::default()
        };
        let palette = Palette::new(WindowAppearance::Light, system);
        assert_eq!(palette.accent, rgb(0x116677));
        assert!(contrast(palette.accent, palette.on_accent) >= 4.5);
        assert_eq!(
            Palette::new(WindowAppearance::Dark, SystemColors::default()).accent,
            rgb(0x60cdff)
        );
    }

    #[test]
    fn list_cards_follow_winui_neutral_state_brushes() {
        for (appearance, selected_rgb, pressed_rgb) in [
            (WindowAppearance::Light, 0xf6f6f6, 0xf9f9f9),
            (WindowAppearance::Dark, 0x373737, 0x333333),
        ] {
            let p = Palette::new(appearance, SystemColors::default());
            let normal = p.list_card(false);
            let selected = p.list_card(true);
            let approximately = |actual: Rgba, expected: Rgba| {
                assert!((actual.r - expected.r).abs() <= 1.0 / 255.0);
                assert!((actual.g - expected.g).abs() <= 1.0 / 255.0);
                assert!((actual.b - expected.b).abs() <= 1.0 / 255.0);
                assert_eq!(actual.a, 1.0);
            };
            assert_eq!(normal.background, p.card_fill);
            assert_ne!(selected.background, normal.background);
            approximately(selected.background, rgb(selected_rgb));
            approximately(normal.pressed, rgb(pressed_rgb));
            assert_eq!(normal.pointer_over, selected.background);
            assert_eq!(selected.pointer_over, normal.pressed);
            assert_eq!(selected.pressed, selected.background);
            assert_eq!(selected.indicator, p.selection);
        }
    }

    #[test]
    fn disabled_controls_use_distinct_neutral_brushes() {
        for appearance in [WindowAppearance::Light, WindowAppearance::Dark] {
            let p = Palette::new(appearance, SystemColors::default());
            assert_ne!(p.disabled_fill, p.surface);
            assert_ne!(p.disabled_text, p.muted);
            assert_ne!(p.disabled_outline, p.outline);
            assert!(contrast(p.disabled_text, p.disabled_fill) < contrast(p.muted, p.surface));
        }
    }

    #[test]
    fn contrast_theme_uses_the_system_highlight_pair() {
        let colors = ContrastColors {
            background: rgb(0),
            foreground: rgb(0xffffff),
            highlight: rgb(0xffff00),
            highlight_text: rgb(0),
            disabled_text: rgb(0x00ffff),
        };
        let system = SystemColors {
            contrast: Some(colors),
            ..SystemColors::default()
        };
        assert!(system.high_contrast());
        let palette = Palette::new(WindowAppearance::Light, system);
        assert_eq!(palette.background, colors.background);
        assert_eq!(palette.accent, colors.highlight);
        assert_eq!(palette.on_accent, colors.highlight_text);
        assert_eq!(palette.disabled_text, colors.disabled_text);
        assert_eq!(palette.disabled_outline, colors.disabled_text);
        assert_eq!(palette.disabled_fill, colors.background);
        let selected = palette.list_card(true);
        assert_eq!(selected.background, colors.highlight);
        assert_eq!(selected.foreground, colors.highlight_text);
        assert_eq!(selected.secondary_text, colors.highlight_text);
        assert_eq!(selected.indicator, colors.highlight_text);
        assert_eq!(palette.list_card(false).background, colors.background);
    }
}
