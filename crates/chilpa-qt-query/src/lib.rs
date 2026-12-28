//! The Library's stack of conditions beyond its columns, as chips: what each
//! condition says, and the edits a click makes on them. The query is the
//! facade's (`chilpa_api::library_query`); this crate is the surface.

mod history;

pub mod bridge {
    pub mod chips;
    pub mod saved;
}

#[cfg(test)]
mod tests {
    /// The window has a text for each sentence the facade says of the copy of
    /// a source's page: one it lacks is read in English in every language.
    #[test]
    fn every_sentence_of_a_pages_copy_has_its_text() {
        let texts = include_str!("../qml/Theme/CopyMessages.js");
        for sentence in chilpa_api::COPY_SENTENCES {
            assert!(texts.contains(&format!("\"{sentence}\": I18n.tr(\"")), "{sentence}");
        }
        assert_eq!(texts.matches(": I18n.tr(\"").count(), chilpa_api::COPY_SENTENCES.len(), "and none that it does not say");
    }
}
