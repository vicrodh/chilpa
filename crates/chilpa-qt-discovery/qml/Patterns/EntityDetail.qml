import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/qml/Components"

// The records of the label, artist or composer chosen in a sidebar view.
Item {
    id: detail
    property string kind: "label"
    property string name: ""
    property var excludedSources: []
    // Whose records an artist's are: "album" for those credited to them, "all" for any they play on.
    property string artistRole: "album"
    property string order: "title"
    // Where the visit keeps how far each one's records were scrolled; empty keeps nothing.
    property string memory: ""
    property Item scrollbarOverlay: null
    readonly property string error: records.error
    readonly property string key: {
        if (!name) return ""
        const payload = { kind: kind, name: name, excluded_sources: excludedSources || [] }
        if (kind === "artist") payload.role = artistRole
        return JSON.stringify(payload)
    }
    signal openRequested()
    function retry() { records.retry() }

    Item {
        id: head
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        height: Math.max(titles.implicitHeight, openButton.height)
        visible: detail.name !== ""

        Column {
            id: titles
            anchors.left: parent.left
            anchors.right: openButton.left
            anchors.rightMargin: Metrics.gap12
            anchors.verticalCenter: parent.verticalCenter
            spacing: Metrics.gap2
            Text {
                objectName: "entitySidebarTitle"
                width: parent.width
                text: detail.name
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.pointSize: Type.section
                font.weight: Type.semibold
                color: Theme.color.textPrimary
            }
            Text {
                width: parent.width
                text: records.ready
                    ? I18n.tr("Albums", I18n.rev) + " · " + I18n.trCount("{} album", "{} albums", records.albums, I18n.rev)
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
            onClicked: detail.openRequested()
        }
    }

    AlbumGridModel {
        id: records
        objectName: "entitySidebarAlbums"
        kind: "discovery"
        key: detail.key
        order: detail.order
        columns: grid.columns
        contentRev: Library.contentRev + Library.rev + Library.remoteRev
    }

    AlbumGrid {
        id: grid
        objectName: "entitySidebarAlbumGrid"
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: head.bottom
        anchors.topMargin: Metrics.gap12
        anchors.bottom: parent.bottom
        visible: detail.name !== "" && records.ready && records.error === ""
        model: records
        scrollbarOverlay: detail.scrollbarOverlay
        onOpen: albumId => Navigation.go("album", albumId)
    }
    ScrollMemory {
        viewport: grid.scrollView
        key: detail.memory !== "" && detail.name !== "" ? detail.memory + "\u001frecords\u001f" + detail.name : ""
    }

    Text {
        anchors.centerIn: grid
        visible: detail.name !== "" && records.ready && records.error === "" && records.albums === 0
        text: I18n.tr("No albums in this selection", I18n.rev)
        textFormat: Text.PlainText
        font.pointSize: Type.body
        color: Theme.color.textSecondary
    }
}
