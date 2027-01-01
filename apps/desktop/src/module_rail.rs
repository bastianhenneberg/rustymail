//! Mail or tasks: the narrow rail at the far left switches the whole window.
//!
//! Which one was open last is kept on the device, in the file `module` in the
//! data directory.

use std::path::{Path, PathBuf};

use gpui_kit::component::{ActiveTheme, Icon, tooltip::Tooltip, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::{Mailbox, Symbol, color_scheme, data_dir};

/// As wide as the word below the icon needs.
pub(crate) const WIDTH: f32 = 72.0;

actions!(rustymail, [ShowMail, ShowTasks]);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AppModule {
    #[default]
    Mail,
    Tasks,
}

impl AppModule {
    /// The key context of the window. Not the same for both: Delete and
    /// Ctrl+A are bound for the mail list, and in the tasks they would reach
    /// mails nobody sees.
    pub(crate) fn key_context(self) -> &'static str {
        match self {
            Self::Mail => "Mailbox",
            Self::Tasks => "Tasks",
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Mail => "mail",
            Self::Tasks => "tasks",
        }
    }

    pub(crate) fn file(data_dir: &str) -> PathBuf {
        Path::new(data_dir).join("module")
    }

    /// Anything unknown is the mail.
    pub(crate) fn read_from(target: &Path) -> Self {
        match std::fs::read_to_string(target) {
            Ok(word) if word.trim() == Self::Tasks.word() => Self::Tasks,
            _ => Self::Mail,
        }
    }

    pub(crate) fn save_to(self, target: &Path) -> std::io::Result<()> {
        if let Some(folder) = target.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(target, self.word())
    }
}

/// Ctrl+1 and Ctrl+2, in both.
pub(crate) fn module_keys() -> Vec<KeyBinding> {
    [AppModule::Mail, AppModule::Tasks]
        .into_iter()
        .map(AppModule::key_context)
        .flat_map(|context| {
            [
                KeyBinding::new(ctrl!("1"), ShowMail, Some(context)),
                KeyBinding::new(ctrl!("2"), ShowTasks, Some(context)),
            ]
        })
        .collect()
}

impl Mailbox {
    pub(crate) fn module_rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let entry = |id, module, symbol, name: &'static str, keys: String| {
            let chosen = self.module == module && self.settings.is_none();
            let theme = cx.theme();
            v_flex()
                .id(id)
                .role(Role::Button)
                .aria_label(name)
                .w_full()
                .py_2()
                .gap_1()
                .items_center()
                .rounded_md()
                .cursor_pointer()
                .text_xs()
                .when(chosen, |entry| {
                    entry.bg(theme.list_active).text_color(theme.foreground)
                })
                .when(!chosen, |entry| {
                    entry
                        .text_color(theme.muted_foreground)
                        .hover(|style| style.bg(theme.list_hover))
                })
                .child(Icon::new(symbol).when(chosen, |icon| {
                    icon.text_color(color_scheme::accent_text(theme))
                }))
                .child(name)
                .tooltip(move |window, cx| {
                    Tooltip::new(format!("{name} ({keys})")).build(window, cx)
                })
                .on_click(
                    cx.listener(move |this, _, window, cx| this.show_module(module, window, cx)),
                )
        };
        v_flex()
            .w(px(WIDTH))
            .h_full()
            .flex_shrink_0()
            .p_1()
            .gap_1()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().sidebar_border)
            .child(entry(
                "module-mail", // i18n: keep — element id
                AppModule::Mail,
                Symbol::Mail,
                mail_texts::module_mail(),
                shortcut!("1"),
            ))
            .child(entry(
                "module-tasks", // i18n: keep — element id
                AppModule::Tasks,
                Symbol::ListTodo,
                mail_texts::module_tasks(),
                shortcut!("2"),
            ))
    }

    /// Switches the window. The mail stays as it was left.
    pub(crate) fn show_module(
        &mut self,
        module: AppModule,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings.is_some() {
            self.close_settings(cx);
        }
        if self.module == module {
            return;
        }
        self.tasks.update(cx, |tasks, cx| tasks.leave_fields(cx));
        self.module = module;
        // The field that had the focus is gone now; without one, no key
        // would arrive any more.
        window.focus(&self.focus_handle, cx);
        if let Err(error) = module.save_to(&AppModule::file(&data_dir())) {
            tracing::warn!(%error, "module not saved");
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn the_last_module_comes_back_and_a_broken_file_is_the_mail() {
        let folder = std::env::temp_dir().join(format!("rustymail-module-{}", std::process::id()));
        let file = AppModule::file(folder.to_str().unwrap());
        assert_eq!(AppModule::read_from(&file), AppModule::Mail);
        for module in [AppModule::Tasks, AppModule::Mail] {
            module.save_to(&file).unwrap();
            assert_eq!(AppModule::read_from(&file), module);
        }
        std::fs::write(&file, "calendar").unwrap();
        assert_eq!(AppModule::read_from(&file), AppModule::Mail);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// An icon that is not embedded leaves a hole and only a line in the log.
    #[test]
    fn every_icon_of_rail_and_tasks_is_in_the_program() {
        for symbol in [
            Symbol::Mail,
            Symbol::ListTodo,
            Symbol::List,
            Symbol::Inbox,
            Symbol::Pencil,
            Symbol::Plus,
            Symbol::Copy,
            Symbol::Download,
            Symbol::RefreshCw,
            Symbol::Settings,
            Symbol::ChevronDown,
            Symbol::ChevronRight,
        ] {
            let path = symbol.path();
            let found = crate::Assets.load(&path).ok().flatten();
            assert!(found.is_some(), "{path}");
        }
    }

    /// Delete in the tasks must never reach a mail.
    #[test]
    fn no_key_of_the_mail_works_in_the_tasks() {
        let tasks = KeyContext::parse(AppModule::Tasks.key_context()).unwrap();
        for binding in crate::mailbox_keys() {
            let predicate = binding.predicate().expect("bound to a context");
            assert!(
                !predicate.eval(std::slice::from_ref(&tasks)),
                "{:?}",
                binding.keystrokes()
            );
        }
        for binding in module_keys().iter().skip(2) {
            let predicate = binding.predicate().expect("bound to a context");
            assert!(predicate.eval(std::slice::from_ref(&tasks)));
        }
    }
}
