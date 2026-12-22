//! The tags documents as QML reads them, each one JSON from the facade, and
//! the writes the screen, the editor and the menus ask for. Every write
//! moves `rev`, which the views pass back when they read, so they read
//! again. Suggestions walk the analyzer's vectors on the queries thread.
#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(i32, rev)]
        type Tags = super::TagsRust;

        /// Every tag, by name: `[{id, label, name, group, uses, vocab}]`.
        #[qinvokable]
        fn all(self: &Tags, rev: i32) -> QString;

        /// The cloud for the picked tag ids (a JSON list): each tag with its
        /// weight, and what the pick selects (`count`, `ms`).
        #[qinvokable]
        fn cloud(self: &Tags, picked: &QString, rev: i32) -> QString;

        /// Lays out the words (`[{id, unit, bold, value, picked}]`) in the
        /// area: `{words: [{id, x, y, width, height, size, weight, shown, faded}], hidden}`.
        #[qinvokable]
        fn pack(self: &Tags, words: &QString, width: f64, height: f64) -> QString;

        /// Plays what the picked tags select together, shuffled or not.
        #[qinvokable]
        fn play(self: &Tags, picked: &QString, shuffled: bool) -> bool;

        /// The "Tags" submenu for the ids of `kind` ("tracks" or "album").
        #[qinvokable]
        fn menu(self: &Tags, kind: &QString, ids: &QString) -> QString;

        /// Does what a "tags:" menu entry asks; the editor opens through
        /// `edit_requested`.
        #[qinvokable]
        fn call(self: Pin<&mut Tags>, act: &QString, kind: &QString, ids: &QString);

        /// Opens the editor for the ids of `kind`, its field focused or not.
        #[qinvokable]
        fn edit(self: Pin<&mut Tags>, kind: &QString, ids: &QString, focus: bool);

        /// The editor's document for the ids of `kind`.
        #[qinvokable]
        fn editor(self: &Tags, kind: &QString, ids: &QString, rev: i32) -> QString;

        /// Puts the tag `tag`, or the one named `name` when `tag` is 0, on
        /// the ids, or takes it off.
        #[qinvokable]
        fn apply(self: Pin<&mut Tags>, kind: &QString, ids: &QString, name: &QString, tag: i64, on: bool) -> QString;

        /// Takes one of the analyzer's words for the ids.
        #[qinvokable]
        fn accept_word(self: Pin<&mut Tags>, kind: &QString, ids: &QString, key: &QString) -> QString;

        /// Renames, regroups or deletes a tag (`{op, id, name?, group?}`).
        #[qinvokable]
        fn change(self: Pin<&mut Tags>, doc: &QString) -> QString;

        /// The occasion lists.
        #[qinvokable]
        fn lists(self: &Tags, rev: i32) -> QString;

        /// What a list's rule holds now: `{matched, picked, ms}`.
        #[qinvokable]
        fn preview(self: &Tags, rule: &QString, rev: i32) -> QString;

        /// Makes or changes a list: `{playlist?, name, all_of, any_of, none_of, minutes?, per_artist?}`.
        #[qinvokable]
        fn save_list(self: Pin<&mut Tags>, doc: &QString) -> QString;

        /// A hand-made copy of what a list holds now.
        #[qinvokable]
        fn copy_list(self: Pin<&mut Tags>, playlist: i64, name: &QString) -> QString;

        /// Where the analyzer stands: `{state: absent | off | setup | ready, analyzed}`.
        #[qinvokable]
        fn mood(self: &Tags, rev: i32) -> QString;

        /// Works the suggestions out away from the window; they arrive
        /// through `suggested`.
        #[qinvokable]
        fn suggest(self: Pin<&mut Tags>);

        /// Takes suggestions: `{key, tracks}`.
        #[qinvokable]
        fn accept(self: Pin<&mut Tags>, doc: &QString) -> QString;

        /// Turns suggestions down: `{key, tracks}`.
        #[qinvokable]
        fn dismiss(self: Pin<&mut Tags>, doc: &QString) -> QString;

        /// Asks where, and writes every tag there.
        #[qinvokable]
        fn export_tags(self: Pin<&mut Tags>);

        /// Asks for a file, and reads its tags in.
        #[qinvokable]
        fn import_tags(self: Pin<&mut Tags>);

        /// The editor has to open for these ids.
        #[qsignal]
        fn edit_requested(self: Pin<&mut Tags>, kind: QString, ids: QString, focus: bool);

        /// The suggestions, as `{groups: [...]}`.
        #[qsignal]
        fn suggested(self: Pin<&mut Tags>, doc: QString);

        /// Something the screen says for a moment.
        #[qsignal]
        fn noticed(self: Pin<&mut Tags>, note: QString);
    }

    impl cxx_qt::Threading for Tags {}
}

use chilpa_qt_kit::{app, page_query};
use cxx_qt::Threading;
use cxx_qt_lib::QString;
use std::pin::Pin;

#[derive(Default)]
pub struct TagsRust {
    rev: i32,
}

fn text(value: &QString) -> String {
    value.to_string()
}

impl qobject::Tags {
    fn moved(mut self: Pin<&mut Self>) {
        let next = self.rev().wrapping_add(1);
        self.as_mut().set_rev(next);
    }

    pub fn all(&self, _rev: i32) -> QString {
        QString::from(&app::with(|api| api.tags_json()))
    }

    pub fn cloud(&self, picked: &QString, _rev: i32) -> QString {
        let picked = text(picked);
        QString::from(&app::with(|api| api.tags_cloud_json(&picked)))
    }

    pub fn pack(&self, words: &QString, width: f64, height: f64) -> QString {
        let words = text(words);
        QString::from(&app::with(|api| api.tags_pack_json(&words, width, height)))
    }

    pub fn play(&self, picked: &QString, shuffled: bool) -> bool {
        let picked = text(picked);
        app::with(|api| api.tags_play(&picked, shuffled))
    }

    pub fn menu(&self, kind: &QString, ids: &QString) -> QString {
        let (kind, ids) = (text(kind), text(ids));
        QString::from(&app::with(|api| api.tags_menu_json(&kind, &ids)))
    }

    pub fn call(mut self: Pin<&mut Self>, act: &QString, kind: &QString, ids: &QString) {
        let (act, kind_text, ids_text) = (text(act), text(kind), text(ids));
        let done: serde_json::Value = serde_json::from_str(&app::with(|api| api.tags_call_json(&act, &kind_text, &ids_text))).unwrap_or_default();
        if done["edit"] == true {
            let focus = done["focus"] == true;
            self.as_mut().edit_requested(kind.clone(), ids.clone(), focus);
            return;
        }
        self.moved();
    }

    pub fn edit(mut self: Pin<&mut Self>, kind: &QString, ids: &QString, focus: bool) {
        self.as_mut().edit_requested(kind.clone(), ids.clone(), focus);
    }

    pub fn editor(&self, kind: &QString, ids: &QString, _rev: i32) -> QString {
        let (kind, ids) = (text(kind), text(ids));
        QString::from(&app::with(|api| api.tags_editor_json(&kind, &ids)))
    }

    pub fn apply(self: Pin<&mut Self>, kind: &QString, ids: &QString, name: &QString, tag: i64, on: bool) -> QString {
        let (kind, ids, name) = (text(kind), text(ids), text(name));
        let done = app::with(|api| api.tags_apply_json(&kind, &ids, &name, tag, on));
        self.moved();
        QString::from(&done)
    }

    pub fn accept_word(self: Pin<&mut Self>, kind: &QString, ids: &QString, key: &QString) -> QString {
        let (kind, ids, key) = (text(kind), text(ids), text(key));
        let done = app::with(|api| api.tags_accept_word(&kind, &ids, &key));
        self.moved();
        QString::from(&done)
    }

    pub fn change(self: Pin<&mut Self>, doc: &QString) -> QString {
        let doc = text(doc);
        let done = app::with(|api| api.tags_edit_json(&doc));
        self.moved();
        QString::from(&done)
    }

    pub fn lists(&self, _rev: i32) -> QString {
        QString::from(&app::with(|api| api.tag_lists_json()))
    }

    pub fn preview(&self, rule: &QString, _rev: i32) -> QString {
        let rule = text(rule);
        QString::from(&app::with(|api| api.tag_list_preview_json(&rule)))
    }

    pub fn save_list(self: Pin<&mut Self>, doc: &QString) -> QString {
        let doc = text(doc);
        let done = app::with(|api| api.tag_list_save_json(&doc));
        self.moved();
        QString::from(&done)
    }

    pub fn copy_list(self: Pin<&mut Self>, playlist: i64, name: &QString) -> QString {
        let name = text(name);
        let done = app::with(|api| api.tag_list_copy_json(playlist, &name));
        self.moved();
        QString::from(&done)
    }

    pub fn mood(&self, _rev: i32) -> QString {
        QString::from(&app::with(|api| api.tags_mood_state_json()))
    }

    pub fn suggest(self: Pin<&mut Self>) {
        let state: serde_json::Value = serde_json::from_str(&app::with(|api| api.tags_mood_state_json())).unwrap_or_default();
        let mood = state["state"] == "ready";
        page_query::query(
            self.qt_thread(),
            move |reader| reader.tags_suggestions_json(mood),
            |tags, doc| tags.suggested(QString::from(&doc)),
            |tags, _| tags.suggested(QString::from("{\"groups\":[]}")),
        );
    }

    pub fn accept(self: Pin<&mut Self>, doc: &QString) -> QString {
        let doc = text(doc);
        let done = app::with(|api| api.tags_accept_json(&doc));
        self.moved();
        QString::from(&done)
    }

    pub fn dismiss(self: Pin<&mut Self>, doc: &QString) -> QString {
        let doc = text(doc);
        let done = app::with(|api| api.tags_dismiss_json(&doc));
        self.moved();
        QString::from(&done)
    }

    pub fn export_tags(self: Pin<&mut Self>) {
        let filters = vec![(app::t("Chilpa tags"), vec!["json".to_string()])];
        let suggested = chilpa_qt_kit::dialogs::file_name(&format!("{}.json", app::t("Tags")));
        let ask = chilpa_qt_kit::dialogs::Ask::Save { suggested, filters };
        chilpa_qt_kit::dialogs::ask(self.qt_thread(), app::t("Export tags"), ask, |tags, path| {
            let path = path.display().to_string();
            let done: serde_json::Value = serde_json::from_str(&app::with(|api| api.tags_export(&path))).unwrap_or_default();
            let note = match done["error"].as_str() {
                Some(error) => error.to_string(),
                None => app::t("Tags exported"),
            };
            tags.noticed(QString::from(&note));
        });
    }

    pub fn import_tags(self: Pin<&mut Self>) {
        let filters = vec![(app::t("Chilpa tags"), vec!["json".to_string()])];
        let ask = chilpa_qt_kit::dialogs::Ask::File { filters };
        chilpa_qt_kit::dialogs::ask(self.qt_thread(), app::t("Import tags"), ask, |mut tags, path| {
            let path = path.display().to_string();
            let done: serde_json::Value = serde_json::from_str(&app::with(|api| api.tags_import(&path))).unwrap_or_default();
            let note = done["error"].as_str().or(done["note"].as_str()).unwrap_or_default().to_string();
            tags.as_mut().moved();
            tags.noticed(QString::from(&note));
        });
    }
}

