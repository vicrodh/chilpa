import QtQuick
import QtTest
import app.chilpa
import app.chilpa.sources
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
    // The search sits at the right end of the header's buttons, and the
    // record's tags among the header's chips.
    function test_the_header_holds_the_search_and_the_tags() {
        const field = findChild(screen, "albumTrackSearch")
        verify(field.mapToItem(screen, field.width, 0).x > screen.width / 2, "at the right of the buttons")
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
}
