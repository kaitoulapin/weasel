use super::{
    DictionaryFile, Settings, Update,
    controls::{button, file_button},
};
use crate::{
    appearance::Palette,
    fluent_components::{ButtonStyle, card, empty, label},
    localization::tr,
};
use gpui::{AnyElement, Context, div, prelude::*};

impl Settings {
    pub(super) fn dictionary_page(&self, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let Some(names) = &self.dictionaries else {
            let message = if self.busy {
                tr("dictionary-loading")
            } else {
                tr("dictionary-not-loaded")
            };
            return empty(message, p).into_any_element();
        };
        if names.is_empty() {
            return empty(tr("dictionary-empty"), p).into_any_element();
        }
        let mut list = div().flex().flex_col().gap_2();
        for (i, name) in names.iter().enumerate() {
            let backup = name.clone();
            let export = name.clone();
            let import = name.clone();
            let style = ButtonStyle {
                enabled: !self.busy,
                primary: false,
            };
            list = list.child(
                card(p)
                    .child(label(name.clone(), tr("dictionary-rime"), p))
                    .child(button(
                        ("backup", i),
                        tr("dictionary-backup"),
                        style,
                        p,
                        move |state, cx| {
                            let name = backup.clone();
                            state.run(cx, move |config| {
                                config.backup(&name).map(|path| Update::FileWritten {
                                    message: localized!("dictionary-backed-up", "path" => path.to_string_lossy().into_owned()),
                                    path,
                                })
                            });
                        },
                        cx,
                    ))
                    .child(file_button(
                        ("export", i),
                        tr("dictionary-export"),
                        style,
                        p,
                        move |state, window, cx| {
                            state.choose_dictionary_file(
                                DictionaryFile::ExportTable(export.clone()),
                                window,
                                cx,
                            )
                        },
                        cx,
                    ))
                    .child(file_button(
                        ("import", i),
                        tr("dictionary-import"),
                        style,
                        p,
                        move |state, window, cx| {
                            state.choose_dictionary_file(
                                DictionaryFile::ImportTable(import.clone()),
                                window,
                                cx,
                            );
                        },
                        cx,
                    )),
            );
        }
        list.into_any_element()
    }
}
