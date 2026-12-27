import QtQuick
import QtTest
import app.chilpa
import app.chilpa.cover.maker
import app.chilpa.sources
import "../../qml/Screens"

// The entry to the cover maker in the menu of a record's cover.
TestCase {
    id: test
    name: "AlbumCoverMaker"
    when: windowShown
    visible: true
    width: 1200; height: 800
    Component { id: pageMaker; AlbumScreen { width: 1100; height: 650 } }

    function init() { CoverMaker.calls = []; CoverMaker.made = [] }

    // A page that shows that record, or that card of a source.
    function showing(id) {
        const page = createTemporaryObject(pageMaker, test)
        findChild(page, "albumChips").parent.parent.detail.selectedId = id
        return page
    }
    function menuOf(page) {
        page.showCoverMenu(page, 40, 40)
        return findChild(page, "albumCoverMenuLoader").item
    }

    function test_a_record_s_cover_is_made_from_its_menu() {
        const menu = menuOf(showing(7))
        compare(menu.entries[0].text, "Create cover…")
        menu.chosen(0)
        compare(CoverMaker.calls, [["request", "album", 7]])
        menu.close()
    }

    function test_one_made_here_is_edited() {
        CoverMaker.made = [7]
        const menu = menuOf(showing(7))
        compare(menu.entries[0].text, "Edit cover…")
        compare(menu.entries[1].act, "choose", "the menu's own rows follow")
        menu.close()
    }

    function test_one_that_is_gone_offers_none() {
        const page = showing(-9)
        findChild(page, "albumChips").parent.parent.detail.found = false
        const menu = menuOf(page)
        compare(menu.entries[0].act, "choose", "there is nothing to make a cover for")
        menu.close()
    }

    function test_a_source_s_playlist_asks_as_a_playlist() {
        const kept = Sources.state
        Sources.state = Object.assign({}, kept, { cards: { "-5": { plugin: "fixture", kind: "album", title: "Record" }, "-6": { plugin: "fixture", kind: "playlist", title: "List", ref: "playlist:1" } } })
        for (const id of [-5, -6]) {
            const menu = menuOf(showing(id))
            menu.chosen(0)
            menu.close()
        }
        compare(CoverMaker.calls, [["request", "album", -5], ["request", "playlist", -6]])
        Sources.state = kept
    }
}
