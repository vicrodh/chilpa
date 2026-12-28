import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.mixtapes

// Every page of the Gallery loads: each type it names is found where the
// page looks for it. A page that does not load shows nothing, and says so
// only in a log nobody reads.
TestCase {
    name: "GalleryPages"

    readonly property var pages: [
        "../../qml/Gallery/Gallery.qml",
        "../../qml/Gallery/GalleryPrimitives.qml",
        "../../qml/Gallery/GalleryComponents.qml",
        "../../qml/Gallery/GalleryPatterns.qml",
        "../../../chilpa-qt-metadata/qml/Gallery/GalleryMetadata.qml",
        "../../../chilpa-qt-sources/qml/Gallery/GalleryPlugins.qml",
        "../../../chilpa-qt-playlists/qml/Gallery/GalleryPlaylists.qml",
        "../../../chilpa-qt-devices/qml/Gallery/GalleryDevices.qml",
        "../../../chilpa-qt-controls/qml/Gallery/GalleryControls.qml",
        "../../../chilpa-qt-queues/qml/Gallery/GalleryQueues.qml",
        "../../../chilpa-qt-lyrics/qml/Gallery/GalleryLyrics.qml",
        "../../../chilpa-qt-server-playback/qml/Gallery/GalleryServerPlayback.qml",
        "../../../chilpa-qt-servers/qml/Gallery/GalleryServers.qml",
        "../../../chilpa-qt-tags/qml/Gallery/GalleryTags.qml",
        "../../../chilpa-qt-blacklist/qml/Gallery/GalleryBlacklist.qml",
        "../../../chilpa-qt-smart-lists/qml/Gallery/GallerySmartLists.qml",
        "../../../chilpa-qt-mixtapes/qml/Gallery/GalleryMixtapes.qml",
        "../../../chilpa-qt-repertoire/qml/Gallery/GalleryRepertoire.qml",
        "../../../chilpa-qt-details/qml/Gallery/GalleryDetails.qml",
        "../../../chilpa-qt-sonic/qml/Gallery/GalleryMoods.qml"
    ]

    function test_every_page_loads_data() {
        return pages.map(page => ({ tag: page.split("/").pop(), page: page }))
    }

    function test_every_page_loads(data) {
        const component = Qt.createComponent(Qt.resolvedUrl(data.page))
        compare(component.status, Component.Ready, component.errorString())
    }

    // The plugins page shows a shelf's controls with every order and
    // grouping a shelf of records can offer, not the two of one still loading.
    function test_the_plugins_page_shows_every_order_and_grouping() {
        const page = createTemporaryObject(Qt.createComponent(Qt.resolvedUrl("../../../chilpa-qt-sources/qml/Gallery/GalleryPlugins.qml")), this)
        const find = item => item.source === "preview section:albums" && item.orders !== undefined ? item : (item.children || []).reduce((found, child) => found || find(child), null)
        const controls = find(page)
        verify(controls, "the page's own shelf controls")
        const order = findChild(controls, "sourceOrder"), grouping = findChild(controls, "sourceGrouping")
        compare([order.options.map(o => o.value), grouping.options.map(o => o.value)],
            [["default", "added", "title", "artist", "label", "genre", "release-date", "duration"], ["", "letter", "artist", "year", "decade"]])
    }

    // The Gallery opens on the listener's own library.
    function test_the_samples_of_collections_are_nobodys() {
        Mixtapes.reset()
        Mixtapes.keep([1, 2, 3].map(id => Mixtapes.mixtape(id, "Real " + id)))
        const page = createTemporaryObject(Qt.createComponent(Qt.resolvedUrl("../../../chilpa-qt-mixtapes/qml/Gallery/GalleryMixtapes.qml")), this)
        const menu = findChild(page, "mixtapeMenu"), before = JSON.stringify(Mixtapes.lists)
        const find = (item, ok) => ok(item) ? item : Array.from(item.children || []).reduce((found, child) => found || find(child, ok), null)
        find(page, item => item.text === "Play next…").clicked()
        const sample = menu.mixtape.id
        verify(sample > 0 && !Mixtapes.lists.some(one => one.id === sample) && sample > 2 ** 40, "no collection gets that id: " + sample)
        for (let at = 0; at < menu.entries.length; ++at) if (menu.entries[at].act) menu.chosen(at)
        compare(JSON.stringify(Mixtapes.lists), before)
        compare(find(page, item => item.objectName === "mixtapeEditorLoader"), null, "no host here answers what the window's menus ask")
        Mixtapes.reset()
    }

    function test_the_page_of_collections_is_there_while_they_are_on() {
        const page = "qrc:/qt/qml/app/chilpa/mixtapes/qml/Gallery/GalleryMixtapes.qml"
        const all = ["qrc:/qt/qml/app/chilpa/tags/qml/Gallery/GalleryTags.qml", page]
        const pieces = Qt.createComponent(Qt.resolvedUrl("../../qml/Gallery/CratePages.qml"))
        compare(pieces.status, Component.Ready, pieces.errorString())
        const shown = createTemporaryObject(pieces, this, { all: all })
        Prefs.collectionsOn = false
        compare(shown.pages, [all[0]])
        Prefs.collectionsOn = true
        compare(shown.pages, all)
        Prefs.collectionsOn = false
    }
}
