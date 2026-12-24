import QtQuick
import QtQuick.Controls.Basic
import app.chilpa.kit
import app.chilpa.repertoire
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// What periods, performers and instruments share: every section one under the other, in
// a tab of Composers or of Compositions, or `only` one of them whole, on a
// page of its own. It is read when it is
// first shown and stays as it was read while it is open. A section is built
// when it comes near the viewport; its height is known before that, so the
// page keeps its place.
Item {
    id: page
    property string kind
    property string only
    property string title
    property string glyph
    property string emptyTitle
    property string emptyText
    // What the head of a section opened whole says beside its name.
    property string wholeDetail
    // "composers", "people" or "works": where a section keeps its rows.
    property string rowsOf
    // A section's heading, over its rows: `parent.section` is its entry.
    property Component heading
    property real headingHeight: Metrics.shelfHeader
    // The room at the left of every section, for a timeline.
    property real indent: 0
    // One row: `parent.entry`, and `parent.near` while it is in sight.
    property Component cell
    property real cellHeight: Metrics.rowRecord
    property real cellWidth: Metrics.discoveryEntryWidth
    property int columnsMost: 2
    // Drawn under a whole section: `parent.section`, `parent.last`.
    property Component backdrop: null

    // The page whose tab this is: it has the margins, the title and what it
    // says while it waits or fails, and its margin holds the scrollbar.
    property Item scrollbarOverlay: null
    readonly property bool tabbed: scrollbarOverlay !== null
    readonly property bool ready: read
    readonly property real inset: tabbed ? 0 : Metrics.contentX
    readonly property real listTop: tabbed ? 0 : Metrics.contentTop + head.height + Metrics.gap16

    readonly property alias pageModel: pageModel
    readonly property bool whole: only !== ""
    // A sample, in the Gallery, instead of what was read.
    property var sample: null
    readonly property var doc: sample || JSON.parse(pageModel.document || "{}")
    readonly property var sections: doc.sections || []
    readonly property var opened: whole ? sections[0] || ({}) : ({})
    readonly property bool read: sample !== null || pageModel.document !== ""
    readonly property string failure: doc.error || ""
    readonly property bool empty: read && failure === "" && sections.length === 0
    readonly property var scrollView: whole ? grid : list
    readonly property real wide: Math.max(0, width - inset * 2) // derived: a margin on both sides

    function columnsIn(room) { return Math.max(1, Math.min(columnsMost, Math.floor(room / cellWidth))) }
    // Where every section starts and how tall it is, before any is built.
    readonly property var places: {
        const columns = columnsIn(wide - indent)
        let at = 0
        return sections.map((section, index) => {
            const height = headingHeight + Metrics.gap8 + Math.ceil((section[rowsOf] || []).length / columns) * cellHeight + (index < sections.length - 1 ? Metrics.section : 0)
            at += height
            return { y: at - height, height: height }
        })
    }
    property bool made: false
    function ask() { if (made && (visible || tabbed) && sample === null) pageModel.request(kind, only) }
    Component.onCompleted: { made = true; ask() }
    onVisibleChanged: if (!tabbed) ask() // a tab is read once, when it opens
    onOnlyChanged: ask()

    RepertoireModel { id: pageModel; objectName: "repertoireModel" }

    Flickable {
        id: list
        objectName: "repertoireSections"
        visible: !page.whole
        x: page.inset
        width: page.wide
        height: page.height
        contentWidth: width
        contentHeight: page.listTop + stack.height + Metrics.contentBottom
        clip: page.tabbed
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ViewportScrollBar { gutter: Metrics.pageGutter; overlayParent: page.scrollbarOverlay || page; bottomClearance: page.tabbed ? 0 : Metrics.floatingPlayerClearance }

        ScreenHead { id: head; visible: !page.tabbed; y: Metrics.contentTop; width: parent.width; title: page.title }
        Item {
            id: stack
            readonly property var end: page.places[page.places.length - 1]
            y: page.listTop
            width: parent.width
            height: end ? end.y + end.height : 0
            Repeater {
                model: page.whole ? [] : page.sections
                Item {
                    id: slot
                    required property var modelData
                    required property int index
                    readonly property var section: modelData
                    readonly property bool last: index === page.sections.length - 1
                    readonly property var rows: modelData[page.rowsOf] || []
                    readonly property int columns: page.columnsIn(width - page.indent)
                    readonly property var place: page.places[index] || ({ y: 0, height: 0 })
                    readonly property real begins: stack.y + place.y
                    // A viewport away on either side, so a section is there before it shows.
                    readonly property bool near: place.height > 0 && begins < list.contentY + list.height * 2 && begins + place.height > list.contentY - list.height // derived: a viewport more on each side
                    property bool built: false
                    onNearChanged: if (near) built = true
                    Component.onCompleted: if (near) built = true
                    objectName: "section:" + modelData.id
                    y: place.y
                    width: stack.width
                    height: place.height

                    Loader { readonly property var section: slot.section; readonly property bool last: slot.last; anchors.fill: parent; active: slot.built && page.backdrop !== null; sourceComponent: page.backdrop }
                    Loader { readonly property var section: slot.section; x: page.indent; width: parent.width - x; height: page.headingHeight; active: slot.built; sourceComponent: page.heading }
                    Repeater {
                        model: slot.built ? slot.rows : []
                        Loader {
                            required property var modelData
                            required property int index
                            readonly property var entry: modelData
                            readonly property bool near: slot.near
                            width: (slot.width - page.indent) / slot.columns
                            height: page.cellHeight
                            x: page.indent + index % slot.columns * width
                            y: page.headingHeight + Metrics.gap8 + Math.floor(index / slot.columns) * height
                            sourceComponent: page.cell
                        }
                    }
                }
            }
        }
    }

    GridView {
        id: grid
        objectName: "repertoireRows"
        visible: page.whole
        x: page.inset
        width: page.wide
        height: page.height
        model: page.whole ? pageModel.count : 0
        cellWidth: width / page.columnsIn(width)
        cellHeight: page.cellHeight
        cacheBuffer: page.cellHeight
        reuseItems: true
        bottomMargin: Metrics.contentBottom
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ViewportScrollBar { gutter: Metrics.pageGutter; overlayParent: page; bottomClearance: Metrics.floatingPlayerClearance }
        header: Item {
            width: grid.width
            height: Metrics.contentTop + wholeHead.height + Metrics.gap16
            ScreenHead { id: wholeHead; objectName: "repertoireHead"; y: Metrics.contentTop; width: parent.width; title: page.opened.name || page.title; count: page.wholeDetail }
        }
        delegate: Loader {
            required property int index
            readonly property var entry: JSON.parse(pageModel.entry(index, pageModel.revision) || "{}")
            readonly property bool near: grid.visible && y + height > grid.contentY && y < grid.contentY + grid.height
            width: grid.cellWidth
            height: grid.cellHeight
            sourceComponent: page.cell
        }
    }

    PageSkeleton { objectName: "repertoireLoading"; visible: pageModel.loading && !page.read }
    Column {
        objectName: "repertoireMessage"
        visible: page.empty || page.failure !== "" && !pageModel.loading
        anchors.centerIn: parent
        width: Math.min(page.wide, Metrics.confirmWidth)
        spacing: Metrics.gap12
        Icon { anchors.horizontalCenter: parent.horizontalCenter; glyph: page.glyph; iconFamily: SourceGlyphs.font; size: Metrics.folderGlyph; color: Theme.color.textTertiary }
        Text {
            objectName: "repertoireMessageTitle"
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.WordWrap
            text: page.failure !== "" ? I18n.tr("Could not read the library", I18n.rev) : page.emptyTitle
            textFormat: Text.PlainText
            font.pointSize: Type.section
            font.weight: Type.heading
            color: Theme.color.textPrimary
        }
        Text {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.WordWrap
            text: page.failure !== "" ? page.failure : page.emptyText
            textFormat: Text.PlainText
            font.pointSize: Type.body
            color: Theme.color.textSecondary
        }
        PillButton { objectName: "repertoireRetry"; visible: page.failure !== ""; anchors.horizontalCenter: parent.horizontalCenter; text: I18n.tr("Retry", I18n.rev); onClicked: page.ask() }
    }
}
