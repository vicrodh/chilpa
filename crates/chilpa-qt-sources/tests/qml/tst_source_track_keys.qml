import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/sources/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/sources/qml/Screens"

// A track list keeps the choices of the listing it read last while it
// moves to another, as the bridge does: dropping them as its key moves
// would change the order the key is written from while it is written. The
// shelf and the listing page read the order kept for the new listing, in
// the key and in the controls alike, and never another listing's choices.
TestCase {
    id: test
    name: "SourceTrackKeys"; when: windowShown; visible: true; width: 1100; height: 800
    SourceShelf { id: shelf; width: parent.width; wrap: true; section: ({title: "Tracks", key: "fixture native:keys:0|tracks", kind: "track", tracks: true}) }
    Component { id: listing; SourceListing { width: test.width; height: test.height; source: "fixture native:keys:page" } }
    property var model: null
    function init() { failOnWarning(/Binding loop detected/) }
    function cleanup() { model = null; shelf.selectedTag = "" }
    function keep(key, order) {
        SettingsModel.keep("ui.source." + key + ".order", order)
        SettingsModel.keep("ui.source." + key + ".descending", "false")
        SettingsModel.keep("ui.source." + key + ".group", "")
    }
    // What the facade says once a listing is read: its choices name it.
    function offer(listing, orders) { model.choices = JSON.stringify({listing: listing, orders: orders, groups: ["name"]}) }
    function findItem(root, matches) {
        if (matches(root)) return root
        for (const child of root.children || []) { const found = findItem(child, matches); if (found) return found }
        return null
    }
    function test_a_track_shelf_reads_the_order_kept_for_the_listing_it_moves_to_data() {
        return [{tag: "by section", byTag: false}, {tag: "by tag", byTag: true}]
    }
    function test_a_track_shelf_reads_the_order_kept_for_the_listing_it_moves_to(data) {
        const a = "fixture native:keys:a " + data.tag + "|tracks", b = "fixture native:keys:b " + data.tag + "|tracks"
        keep(a, "duration"); keep(b, "label")
        model = findChild(shelf, "shelfTracks")
        const sorting = findChild(shelf, "sourceOrder").parent
        shelf.section = data.byTag ? {title: "Tracks", key: a, kind: "track", tracks: true, tags: [{slug: "b", name: "B", key: b}]} : {title: "Tracks", key: a, kind: "track", tracks: true}
        offer(a, ["default", "title", "duration"])
        compare(model.key, [a, "duration:asc", ""].join("\u001f"))
        if (data.byTag) shelf.selectedTag = "b"
        else shelf.section = {title: "Tracks", key: b, kind: "track", tracks: true}
        const moved = [model.key, sorting.sort]
        offer(b, ["default", "title", "label"])
        const known = [model.key, sorting.sort]
        offer(b, ["default", "title"])
        const gone = [model.key, sorting.sort]
        compare(moved, [[b, "label:asc", ""].join("\u001f"), "label:asc"], "the order kept for it, never what the last listing offered")
        compare(known, [[b, "label:asc", ""].join("\u001f"), "label:asc"])
        compare(gone, [[b, "default:asc", ""].join("\u001f"), "default:asc"], "once known, an order it does not offer reads as Default")
    }
    function test_a_listing_page_reads_the_order_kept_for_the_listing_it_moves_to() {
        const a = "fixture native:keys:page-a", b = "fixture native:keys:page-b"
        keep(a, "duration"); keep(b, "label")
        const page = createTemporaryObject(listing, test, {source: a})
        model = findItem(page, item => item.viTrackList === true).model
        const controls = findChild(page, "sourceOrder").parent
        offer(a, ["default", "title", "duration"])
        compare(model.key, [a, "duration:asc", "", ""].join("\u001f"))
        page.source = b
        const moved = [model.key, controls.sort]
        offer(b, ["default", "title", "label"])
        compare(moved, [[b, "label:asc", "", ""].join("\u001f"), "label:asc"], "the order kept for it, never what the last listing offered")
        compare([model.key, controls.sort], [[b, "label:asc", "", ""].join("\u001f"), "label:asc"])
    }
}
