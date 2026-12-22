import QtQuick
import app.chilpa
import app.chilpa.kit

// Lazy sidebar view for ArtistsScreen; stays unloaded while in Grid mode (ADR-018).
Loader {
    id: loader
    property var artists: null
    property string role: "album"
    property string query: ""
    property string memory: ""
    property Item scrollbarOverlay: null
    signal openArtist(var artist)
    active: false
    visible: active && !!artists && artists.ready && artists.error === "" && artists.albums > 0
    sourceComponent: EntitySidebarBrowser {
        entityKind: "artist"
        total: loader.artists ? loader.artists.albums : 0
        revision: loader.artists ? loader.artists.rev : 0
        letters: loader.artists ? JSON.parse(loader.artists.groupIndex || "[]") : []
        excludedSources: Library.excludedSources
        artistRole: loader.role
        query: loader.query
        memory: loader.memory
        scrollbarOverlay: loader.scrollbarOverlay
        ready: !!loader.artists && loader.artists.ready
        nameAt: (index, rev) => loader.artists ? loader.artists.title(index, rev) : ""
        // No count: a card's is not how many records open here, where a source's join the library's.
        entryAt: (index, rev) => {
            const raw = JSON.parse((loader.artists ? loader.artists.artist(index, rev) : "") || "{}")
            const first = (raw.sources || [])[0] || ({})
            return {
                name: raw.title || "",
                portrait: raw.portrait || (first.local ? first.image || "" : ""),
                raw: raw
            }
        }
        onOpenFullPage: raw => loader.openArtist(raw)
    }
}
