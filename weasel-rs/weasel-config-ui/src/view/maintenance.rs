use super::{
    Settings, Update,
    controls::{button, button_content},
};
use crate::{
    appearance::Palette,
    fluent_components::{ButtonStyle, card, fluent_icon, label},
    localization::tr,
};
use gpui::{AnyElement, Context, div, prelude::*, px};
use weasel_config::{Config, Folder};

impl Settings {
    pub(super) fn maintenance_page(&self, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let mut content = div().flex().flex_col().gap_1();
        type Operation = fn(Config) -> weasel_config::Result<()>;
        let operations: [(_, _, _, _, _, Operation); 2] = [
            (
                "deploy",
                "\u{e72c}",
                "deploy",
                "deploy-description",
                "deploy-done",
                Config::deploy,
            ),
            (
                "sync",
                "\u{e895}",
                "sync",
                "sync-description",
                "sync-done",
                Config::sync,
            ),
        ];
        for (id, glyph, title, description, done, operation) in operations {
            content = content.child(
                card(p)
                    .child(fluent_icon(glyph))
                    .child(label(tr(title), tr(description), p))
                    .child(button(
                        id,
                        tr(title),
                        ButtonStyle {
                            enabled: !self.busy,
                            primary: false,
                        },
                        p,
                        move |state, cx| {
                            state.run(cx, move |config| {
                                operation(config)?;
                                Ok(Update::Done(tr(done)))
                            })
                        },
                        cx,
                    )),
            );
        }
        content = content.child(
            div()
                .mt_4()
                .mb_2()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(tr("section-folders")),
        );
        if let Some(error) = &self.folder_launch.error {
            content = content.child(
                card(p).text_color(p.error).child(
                    div()
                        .id("folder-error")
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal()
                        .overflow_x_hidden()
                        .overflow_y_scroll()
                        .max_h(px(84.))
                        .child(error.clone()),
                ),
            );
        }
        for (id, glyph, title, description, folder) in [
            (
                "open-user-folder",
                "\u{e77b}",
                "folder-user",
                "folder-user-description",
                Folder::User,
            ),
            (
                "open-program-folder",
                "\u{e71d}",
                "folder-program",
                "folder-program-description",
                Folder::Program,
            ),
            (
                "open-log-folder",
                "\u{e8a5}",
                "folder-log",
                "folder-log-description",
                Folder::Log,
            ),
        ] {
            content = content.child(
                card(p)
                    .child(fluent_icon(glyph))
                    .child(label(tr(title), tr(description), p))
                    .child(button_content(
                        id,
                        tr(title).into(),
                        tr("folder-open"),
                        ButtonStyle {
                            enabled: !self.busy,
                            primary: false,
                        },
                        p,
                        move |state, cx| state.open_folder(folder, cx),
                        cx,
                    )),
            );
        }
        content
            .child(self.preferences_section(p, cx))
            .into_any_element()
    }
}
