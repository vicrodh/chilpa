import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "../Components"

// Master-detail browse view for Labels, Artists and Composers: a left A-Z rail
// with quick letter jump, paired with the selected entity's albums on the right.
Item {
    id: browser
    property string entityKind: "label"
    property int total: 0
    property int revision: 0
    property var letters: []
    property var entryAt: null
    property var seekRange: null
    property var excludedSources: []
    property string artistRole: "album"
    property string albumOrder: "title"
    property Item scrollbarOverlay: null
    property bool ready: true
    property string emptyText: ""
    property string selectedName: ""
    property var selectedRaw: null
    signal openFullPage(var raw)

    readonly property alias scrollView: detailGrid.scrollView
    readonly property string error: detailAlbums.error
    readonly property var headingByIndex: {
        const map = ({})
        const items = Array.isArray(letters) ? letters : []
        for (let i = 0; i < items.length; ++i) {
            const pair = items[i]
            if (Array.isArray(pair) && pair.length >= 2) map[pair[0]] = pair[1]
        }
        return map
    }
    readonly property string detailKey: {
        if (!selectedName) return ""
        const payload = { kind: entityKind, name: selectedName, excluded_sources: excludedSources || [] }
        if (entityKind === "artist") payload.role = artistRole
        return JSON.stringify(payload)
    }

    function readEntry(index) {
        if (!entryAt || index < 0 || index >= total) return ({})
        return entryAt(index, revision) || ({})
    }
    function selectItem(item) {
        if (!item || !item.name) return
        selectedName = item.name
        selectedRaw = item.raw || item
    }
    function ensureSelection() {
        if (total <= 0) { selectedName = ""; selectedRaw = null; return }
        if (selectedName !== "") {
            const probe = Math.min(total, Metrics.discoveryPageSize)
            for (let i = 0; i < probe; ++i) {
                const candidate = readEntry(i)
                if (candidate.name === selectedName) { selectedRaw = candidate.raw || candidate; return }
            }
        }
        const first = readEntry(0)
        if (first && first.name) selectItem(first)
    }
    function requestVisible() {
        if (!visible || !seekRange || total <= 0) return
        const first = Math.max(0, Math.floor(railList.contentY / Metrics.scenePanelRow) - Metrics.gap4)
        const count = Math.ceil(railList.height / Metrics.scenePanelRow) + Metrics.gap8
        seekRange(first, Math.min(total - 1, first + count))
    }
    function jumpTo(rowIndex) {
        if (rowIndex < 0 || rowIndex >= total) return
        if (seekRange) seekRange(rowIndex, Math.min(total - 1, rowIndex + Metrics.discoveryPreview * Metrics.gap4))
        railList.positionViewAtIndex(rowIndex, ListView.Beginning)
    }
    function retry() { detailAlbums.retry() }

    onTotalChanged: { Qt.callLater(requestVisible); Qt.callLater(ensureSelection) }
    onRevisionChanged: Qt.callLater(ensureSelection)
    onVisibleChanged: if (visible) { Qt.callLater(requestVisible); Qt.callLater(ensureSelection) }

    Item {
        id: railPane
        anchors.left: parent.left
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        width: Metrics.scenePanelRailWidth + (alphaRail.visible ? alphaRail.width + Metrics.gap4 : 0)

        ListView {
            id: railList
            objectName: "entitySidebarList"
            anchors.left: parent.left
            anchors.right: alphaRail.visible ? alphaRail.left : parent.right
            anchors.rightMargin: alphaRail.visible ? Metrics.gap4 : 0
            anchors.top: parent.top
            anchors.bottom: parent.bottom
            model: browser.total
            clip: true
            reuseItems: true
            cacheBuffer: Metrics.scenePanelRow * Metrics.gap6
            bottomMargin: Metrics.contentBottom
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ViewportScrollBar {}
            onContentYChanged: browser.requestVisible()
            onHeightChanged: Qt.callLater(browser.requestVisible)

            delegate: EntitySidebarRow {
                id: itemRow
                required property int index
                readonly property var itemData: browser.readEntry(index)
                objectName: "entitySidebarRow:" + (itemData.name || "")
                width: railList.width - Metrics.gap8
                heading: browser.headingByIndex[index] || ""
                name: itemData.name || ""
                detail: itemData.detail || ""
                kind: browser.entityKind
                portrait: itemData.portrait || ""
                selected: itemData.name !== undefined && itemData.name !== "" && itemData.name === browser.selectedName
                activeImages: browser.visible && itemRow.y + itemRow.height > railList.contentY && itemRow.y < railList.contentY + railList.height
                onActivated: browser.selectItem(itemData)
            }
        }

        AlphaIndexRail {
            id: alphaRail
            objectName: "entityAlphaRail"
            visible: Array.isArray(browser.letters) && browser.letters.length > 0
            letters: browser.letters
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            onJumped: (rowIndex) => browser.jumpTo(rowIndex)
        }
    }

    Rectangle {
        id: divider
        anchors.left: railPane.right
        anchors.leftMargin: Metrics.gap8
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        width: Metrics.hairline
        color: Theme.color.strokeHairline
    }

    Item {
        id: detailPane
        anchors.left: divider.right
        anchors.leftMargin: Metrics.gap16
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.bottom: parent.bottom

        Item {
            id: detailHead
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            height: Math.max(titleColumn.implicitHeight, openButton.height)
            visible: browser.selectedName !== ""

            Column {
                id: titleColumn
                anchors.left: parent.left
                anchors.right: openButton.left
                anchors.rightMargin: Metrics.gap12
                anchors.verticalCenter: parent.verticalCenter
                spacing: Metrics.gap2
                Text {
                    objectName: "entitySidebarTitle"
                    width: parent.width
                    text: browser.selectedName
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    font.pointSize: Type.section
                    font.weight: Type.semibold
                    color: Theme.color.textPrimary
                }
                Text {
                    width: parent.width
                    text: detailAlbums.ready
                        ? I18n.tr("Albums", I18n.rev) + " · " + I18n.trCount("{} album", "{} albums", detailAlbums.albums, I18n.rev)
                        : I18n.tr("Albums", I18n.rev)
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    font.pointSize: Type.meta
                    color: Theme.color.textSecondary
                }
            }

            PillButton {
                id: openButton
                objectName: "entitySidebarOpenFull"
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                compact: true
                glyph: Icons.chevronRight
                text: I18n.tr("Open page", I18n.rev)
                onClicked: if (browser.selectedRaw) browser.openFullPage(browser.selectedRaw)
            }
        }

        AlbumGridModel {
            id: detailAlbums
            objectName: "entitySidebarAlbums"
            kind: "discovery"
            key: browser.detailKey
            order: browser.albumOrder
            columns: detailGrid.columns
            contentRev: Library.contentRev + Library.rev + Library.remoteRev
        }

        AlbumGrid {
            id: detailGrid
            objectName: "entitySidebarAlbumGrid"
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: detailHead.bottom
            anchors.topMargin: Metrics.gap12
            anchors.bottom: parent.bottom
            visible: browser.selectedName !== "" && detailAlbums.ready && detailAlbums.error === ""
            model: detailAlbums
            scrollbarOverlay: browser.scrollbarOverlay
            onOpen: albumId => Navigation.go("album", albumId)
        }

        Text {
            anchors.centerIn: detailGrid
            visible: browser.selectedName !== "" && detailAlbums.ready && detailAlbums.error === "" && detailAlbums.albums === 0
            text: I18n.tr("No albums in this selection", I18n.rev)
            textFormat: Text.PlainText
            font.pointSize: Type.body
            color: Theme.color.textSecondary
        }
    }
}
