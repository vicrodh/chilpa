import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The column titles of a track list, over the same widths as its rows; the
// columns hold their names (`TrackColumns.names`) and fit them.
Item {
    id: head

    property TrackColumns cols
    // A list that can be reordered from its titles, and the order in use.
    property bool sortable: false
    property string order

    signal sortRequested(string order)

    readonly property var titles: [
        { x: cols.indexX, w: cols.showIndex ? cols.index - Metrics.gap8 : 0, right: true, text: "#", sort: "" },
        { x: cols.titleX, w: cols.titleW, right: false, text: cols.names.title, sort: "title" },
        { x: cols.artistX, w: cols.artistW, right: false, text: cols.names.artist, sort: "artist" },
        { x: cols.albumX, w: cols.albumW, right: false, text: cols.names.album, sort: "album" },
        { x: cols.composerX, w: cols.composer, right: false, text: cols.names.composer, sort: "" },
        { x: cols.genreX, w: cols.genre, right: false, text: cols.names.genre, sort: "" },
        { x: cols.labelX, w: cols.label, right: false, text: cols.names.label, sort: "" },
        { x: cols.yearX, w: cols.year, right: false, text: cols.names.year, sort: "" },
        { x: cols.sourceX, w: cols.sourceWidth, right: false, text: cols.names.source, sort: "" },
        { x: cols.qualityX, w: cols.quality, right: false, text: cols.names.quality, sort: "" },
        { x: cols.formatX, w: cols.format, right: false, text: cols.names.format, sort: "" },
        { x: cols.bitsX, w: cols.bits, right: false, text: cols.names.bits, sort: "" },
        { x: cols.rateX, w: cols.rate, right: false, text: cols.names.rate, sort: "" },
        { x: cols.ratingX, w: cols.rating, right: false, text: cols.names.rating, sort: "" },
        { x: cols.playsX, w: cols.plays, right: true, text: cols.names.plays, sort: "plays" },
        { x: cols.timeX, w: cols.time, right: true, text: cols.names.time, sort: "duration" }
    ]

    width: cols.width
    height: Metrics.rowHeader

    Repeater {
        model: head.titles

        Text {
            required property var modelData
            readonly property bool active: head.sortable && modelData.sort !== "" && modelData.sort === head.order
            x: modelData.x
            width: Math.max(0, modelData.w - Metrics.gap8)
            visible: modelData.w > 0
            anchors.verticalCenter: parent ? parent.verticalCenter : undefined
            text: modelData.text
            horizontalAlignment: modelData.right ? Text.AlignRight : Text.AlignLeft
            elide: Text.ElideRight
            font.pointSize: Type.label
            font.weight: active ? Type.bold : Type.medium
            color: active ? Theme.color.textPrimary : Theme.color.textSecondary

            HoverHandler { enabled: head.sortable && modelData.sort !== ""; cursorShape: Qt.PointingHandCursor }
            TapHandler {
                enabled: head.sortable && modelData.sort !== ""
                onTapped: head.sortRequested(modelData.sort)
            }
        }
    }

    Rectangle {
        anchors.bottom: parent.bottom
        width: parent.width
        height: 1
        color: Theme.color.strokeHairline
    }
}
