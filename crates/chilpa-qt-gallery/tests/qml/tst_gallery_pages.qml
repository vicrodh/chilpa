import QtQuick
import QtTest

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
}
