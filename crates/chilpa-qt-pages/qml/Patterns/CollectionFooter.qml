import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// Under a collection's last row: the skeleton while the first rows load,
// "No results", or the next page coming. A list narrowed by column filters
// is empty only once its copy was read whole.
Column {
    id: footer

    // The screen: whether it is loading, the view it shows, its header and state.
    required property var page
    required property var collection
    // The page's CollectionFiltering, or null.
    property var filtering: null
    property bool silentWork: false
    // The list's row height, and the height the skeleton fills.
    property real rowHeight: 0
    property real viewHeight: 0
    readonly property bool fromCopy: !!filtering && filtering.window !== collection
    // The height the view shows under this footer's top, above its bottom margin.
    readonly property var view: page.scrollView ?? null
    readonly property real room: view ? view.height - view.bottomMargin - (y - view.contentY) : 0

    spacing: Metrics.gap16
    // A grid's skeleton draws its own selection ring, which the header already left.
    topPadding: page.loading && page.shownMode === "grid" ? -Metrics.cardRing : 0
    Loader {
        objectName: "collectionSkeleton"
        width: parent.width
        active: footer.page.loading
        visible: active
        sourceComponent: ShelfSkeleton {
            readonly property real pitch: tracks ? footer.rowHeight || Metrics.rowRich : cardWidth + Metrics.cardTextGap + Metrics.cardTextHeight
            tracks: footer.page.shownMode === "list"
            oneRow: false
            headerHeight: 0
            trackRowHeight: pitch
            count: tracks ? Math.min(Metrics.trackSkeletonMaxRows, Math.ceil(footer.viewHeight / pitch)) : Math.max(1, columns) * Math.ceil(footer.viewHeight / pitch)
        }
    }
    // As Tracks says it has no match (TracksScreen.qml:249): centred in the room the list leaves.
    Text {
        objectName: "collectionEmpty"
        visible: footer.fromCopy ? footer.filtering.copyEmpty
            : !footer.collection.busy && !footer.page.about.updating && footer.collection.count === 0 && !footer.page.state.error
        x: Math.round((footer.width - width) / 2) // derived: centred across
        width: Math.ceil(implicitWidth)
        topPadding: Math.max(0, Math.round((footer.room - Math.ceil(contentHeight)) / 2)) // derived: centred in the room
        text: I18n.tr("No results", I18n.rev)
        font.pointSize: Type.body
        color: Theme.color.textSecondary
    }
    BusyIndicator {
        objectName: "collectionPagingFeedback"
        visible: !footer.fromCopy && footer.collection.busy && !footer.silentWork && footer.collection.count > 0
        width: Metrics.button32
        height: width
        running: visible && footer.page.activePage
    }
}
