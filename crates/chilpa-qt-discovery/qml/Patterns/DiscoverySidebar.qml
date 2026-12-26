import QtQuick
import app.chilpa.kit

// The sidebar view of Labels and Composers: the rows the page's query found,
// as the browser reads them.
EntitySidebarBrowser {
    id: sidebar
    // "labels" or "composers", and the model that holds their rows.
    property string kind: "labels"
    property var dataSource: null
    function decoded(row) { try { return JSON.parse(row || "{}") || {} } catch (_) { return {} } }
    playerClearance: 0 // the content already ends above the player
    entityKind: kind === "labels" ? "label" : "composer"
    total: dataSource ? dataSource.count : 0
    revision: dataSource ? dataSource.revision : 0
    // A composer's count takes loose tracks and every edition, which their records here do not.
    entryAt: (index, rev) => {
        const raw = sidebar.decoded(sidebar.dataSource?.entry(index, rev))
        return { name: raw.name || "", detail: raw.name && raw.kind === "label" ? I18n.trCount("{} album", "{} albums", raw.albums || 0, I18n.rev) : "", portrait: raw.portrait || "", raw: raw }
    }
    seekRange: (first, last) => sidebar.dataSource?.seek(first, last)
}
