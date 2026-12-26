import QtQuick
import QtTest
import app.chilpa
import app.chilpa.details
import app.chilpa.sources
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Screens"

// A record's rows are found by what is typed above them, once the typing
// stops, and a new record starts with nothing typed.
TestCase {
    id: test
    name: "AlbumTrackSearch"
    when: windowShown
    visible: true
    width: 1200; height: 800

    AlbumScreen { id: screen; width: 1200; height: 800 }
    Component { id: screenComponent; AlbumScreen {} }
    readonly property var cards: ({"-5": {plugin: "fixture", kind: "album", title: "Record"}, "-6": {plugin: "fixture", kind: "playlist", title: "List", ref: "playlist:1"}})
    // The one on screen of the items with this name: the hero and a source's
    // header hold the same buttons.
    function shown(item, name) {
        if (item.objectName === name && item.visible) return item
        for (const child of item.children) { const found = shown(child, name); if (found) return found }
        return null
    }
    function named(item, name) {
        let found = item.objectName === name ? [item] : []
        for (const child of item.children) found = found.concat(named(child, name))
        return found
    }

    function test_what_is_typed_reaches_the_rows_and_a_new_record_clears_it() {
        const field = findChild(screen, "albumTrackSearch")
        const rows = findChild(screen, "albumTracks")
        verify(field); verify(rows)
        field.text = "birks"
        tryCompare(rows, "key", "birks")
        field.text = "  birks of  "
        tryCompare(rows, "key", "birks of", 2000, "trimmed once the typing stops")
        screen.albumId = 42
        compare(field.text, "")
        tryCompare(rows, "key", "")
    }
    // The details follow the edition or copy the page shows, only while they
    // are open and the page is the one on screen.
    function test_the_details_are_told_what_the_page_shows() {
        const detail = findChild(screen, "albumChips").parent.parent.detail
        const kept = detail.selectedId
        detail.selectedId = 11
        compare(Details.shown, 0, "closed, nothing is told")
        Details.open = true
        compare(Details.shown, 11)
        detail.selectedId = 12
        compare(Details.shown, 12)
        screen.visible = false
        detail.selectedId = 13
        compare(Details.shown, 12, "a page behind another says nothing")
        screen.visible = true
        compare(Details.shown, 13)
        Details.open = false; Details.shown = 0
        detail.selectedId = kept
    }
    // The search sits at the right end of the header's buttons, and the
    // record's tags among the header's chips.
    function test_the_header_holds_the_search_and_the_tags() {
        const field = findChild(screen, "albumTrackSearch")
        verify(field.mapToItem(screen, field.width, 0).x > screen.width / 2, "at the right of the buttons")
        const play = shown(screen, "albumPlay"), middle = item => item.mapToItem(screen, 0, item.height / 2).y
        fuzzyCompare(middle(field), middle(play), 1, "on their row while it has room")
        compare(findChild(screen, "albumTagLine").parent.parent.objectName, "albumChips")
    }
    // A source's record holds the same search and tags in its own header, and
    // the hidden hero loads neither.
    function test_a_source_record_s_header_holds_the_search() {
        const kept = Sources.state
        Sources.state = Object.assign({}, kept, {cards: test.cards})
        const detail = findChild(screen, "albumChips").parent.parent.detail
        const rows = findChild(screen, "albumTracks")
        detail.selectedId = -5
        let field = null
        tryVerify(() => (field = shown(screen, "albumTrackSearch")) !== null)
        compare(named(screen, "albumTrackSearch").length, 1)
        compare(named(screen, "albumTagLine").length, 1)
        field.text = "harbour"
        tryCompare(rows, "key", "harbour", 2000)
        detail.selectedId = 0
        tryCompare(rows, "key", "")
        Sources.state = kept
    }
    // A card whose plugin is gone has no source header: the hero shows it,
    // with the search.
    function test_a_card_without_its_plugin_keeps_the_hero_and_its_search() {
        const hero = findChild(screen, "albumChips").parent.parent
        hero.detail.selectedId = -9
        tryVerify(() => hero.visible)
        const field = shown(screen, "albumTrackSearch")
        verify(field, "the search is on screen")
        compare(named(screen, "albumTrackSearch").length, 1)
        verify(hero.trailingItem && hero.trailingItem.typed !== undefined)
        hero.detail.selectedId = 0
    }
    // At the narrowest window (960, the sidebar and the queue open) the header
    // is about 380 wide: Play and Shuffle keep one row, and the search goes
    // under them, inside the text column, for a record, a source's record and
    // a source's playlist with its sort.
    function test_a_narrow_header_keeps_its_buttons_and_the_search_off_the_cover() {
        const kept = Sources.state
        Sources.state = Object.assign({}, kept, {cards: test.cards})
        const page = createTemporaryObject(screenComponent, test, {width: 380 + Metrics.contentX * 2, height: 800})
        const detail = findChild(page, "albumChips").parent.parent.detail
        findChild(page, "albumTracks").append({trackId: 1, rowKind: 0, number: 1, title: "Track", artist: "Band", album: "Record", sourceName: "", duration: "3:00", plays: 0,
            quality: "FLAC", tier: 2, available: true, playing: false, selected: false, headerLabel: "", headerMeta: "", art: ""})
        for (const [id, what] of [[3, "a record"], [-5, "a source's record"], [-6, "a source's playlist"]]) {
            detail.selectedId = id
            tryVerify(() => shown(page, "albumTrackSearch") !== null, 1000, what)
            waitForRendering(page)
            const play = shown(page, "albumPlay"), shuffle = shown(page, "albumShuffle"), search = shown(page, "albumTrackSearch"), title = shown(page, "advisoryText")
            const top = item => item.mapToItem(page, 0, 0).y
            verify(play && shuffle, what + ": Play and Shuffle")
            fuzzyCompare(top(shuffle), top(play), 1, what + ": Play and Shuffle share a row")
            const left = search.mapToItem(page, 0, 0).x, column = title.mapToItem(page, 0, 0).x
            verify(left >= column - 0.5, what + ": the search starts in the text column, " + left + " of " + column)
            verify(left + search.width <= page.width - Metrics.contentX + 0.5, what + ": and ends in it")
            verify(top(search) >= top(play) + play.height, what + ": on a line under the buttons")
            if (id === -6) verify(shown(page, "playlistSort"), "a source's playlist keeps its sort")
        }
        Sources.state = kept
    }
}
