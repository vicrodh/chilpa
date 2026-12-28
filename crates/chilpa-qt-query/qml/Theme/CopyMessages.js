.pragma library

// What the facade says when the copy of a source's page cannot be read, in
// the reader's language. Its sentences are fixed (`chilpa_api::COPY_SENTENCES`)
// and call that page a collection, which here is another thing: each is said
// with a text of its own. Anything else is shown as it came, or as the
// catalogs have it.
function said(text, I18n) {
    const known = {
        "The collection changed while it was being read.": I18n.tr("This page changed while it was being read.", I18n.rev),
        "The collection keeps returning the same pages.": I18n.tr("This page keeps returning the same items.", I18n.rev),
        "The collection copy was removed while it was being read.": I18n.tr("The copy of this page was removed while it was being read.", I18n.rev),
        "The collection could not be read.": I18n.tr("This page could not be read.", I18n.rev),
        "The collection address is invalid.": I18n.tr("The address of this page is invalid.", I18n.rev),
        "The collection copy could not be opened.": I18n.tr("The copy of this page could not be opened.", I18n.rev),
        "The collection copy could not be read.": I18n.tr("The copy of this page could not be read.", I18n.rev),
        "The selected item is no longer available.": I18n.tr("The selected item is no longer available.", I18n.rev),
        "The source library is still loading. Please try again.": I18n.tr("The source library is still loading. Please try again.", I18n.rev),
        "This column cannot be filtered.": I18n.tr("This column cannot be filtered.", I18n.rev)
    }
    return known[text] ?? I18n.tr(text, I18n.rev)
}
