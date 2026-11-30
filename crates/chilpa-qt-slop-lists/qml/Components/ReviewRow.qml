import QtQuick
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// One row of a list under review: its place, the track, its record, where
// it came from and its quality, and the ways to move it or take it out.
Item {
    id: row
    // {title, artist, album, year, why, origin, like, source, from_label, quality}
    property var entry: ({})
    property int place: 0
    property int last: 0
    signal remove()
    signal move(int to)

    readonly property var quality: entry.quality || ({})
    function came(origin) {
        return origin === "replacement" ? I18n.tr("Replacement", I18n.rev) : origin === "similar" ? I18n.tr("Sounds alike", I18n.rev)
            : origin === "library" ? I18n.tr("Picked from your library", I18n.rev) : origin === "plugin" ? I18n.tr("From your plugins", I18n.rev) : I18n.tr("From the model", I18n.rev)
    }
    function format(quality) {
        if (!quality.codec) return ""
        if (quality.rate >= SlopTheme.dsdRate) return "DSD" + Math.round(quality.rate / SlopTheme.dsdBase)
        const rate = quality.rate > 0 ? "/" + String(Math.round(quality.rate / 100) / 10) : "" // derived: hertz to kilohertz with one decimal
        return String(quality.codec).toUpperCase() + (quality.bits > 0 ? " " + quality.bits + rate : "")
    }

    implicitHeight: Metrics.rowWork
    ListRowSurface { anchors.fill: parent; hovered: pointer.hovered }
    HoverHandler { id: pointer }

    Row {
        anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; leftMargin: Metrics.gap8; rightMargin: Metrics.gap8 }
        spacing: Metrics.gap12
        Text { width: SlopTheme.number; text: String(row.place + 1); color: Theme.color.textTertiary; font.pixelSize: Type.small; font.features: { "tnum": 1 }; anchors.verticalCenter: parent.verticalCenter }
        Column {
            width: parent.width - SlopTheme.number - SlopTheme.origin - SlopTheme.quality - tools.width - Metrics.gap12 * 4 // derived: what the fixed columns leave
            anchors.verticalCenter: parent.verticalCenter
            Text { width: parent.width; elide: Text.ElideRight; text: row.entry.title || ""; color: Theme.color.textPrimary; font.pixelSize: Type.row; font.weight: Type.medium }
            Text {
                width: parent.width
                elide: Text.ElideRight
                text: [row.entry.artist, row.entry.album, row.entry.year].filter(part => part !== undefined && part !== null && part !== "").join(" · ")
                color: Theme.color.textSecondary
                font.pixelSize: Type.small
            }
        }
        Row {
            width: SlopTheme.origin
            spacing: Metrics.gap6
            anchors.verticalCenter: parent.verticalCenter
            Rectangle { width: SlopTheme.dot; height: SlopTheme.dot; radius: SlopTheme.dot / 2; color: SlopTheme.of(row.entry.origin); anchors.verticalCenter: parent.verticalCenter } // derived: a round dot
            Column {
                width: SlopTheme.origin - SlopTheme.dot - Metrics.gap6 // derived: what the dot leaves
                Text { objectName: "slopCame"; width: parent.width; elide: Text.ElideRight; text: row.came(row.entry.origin); color: Theme.color.textSecondary; font.pixelSize: Type.small }
                Text { width: parent.width; elide: Text.ElideRight; visible: text !== ""; text: row.entry.from_label || ""; color: Theme.color.textTertiary; font.pixelSize: Type.micro }
            }
        }
        Text { width: SlopTheme.quality; elide: Text.ElideRight; text: row.format(row.quality); color: Theme.color.textTertiary; font.pixelSize: Type.small; anchors.verticalCenter: parent.verticalCenter }
        Row {
            id: tools
            anchors.verticalCenter: parent.verticalCenter
            opacity: pointer.hovered ? 1 : 0
            IconButton { objectName: "slopUp"; tip: I18n.tr("Move up", I18n.rev); glyph: Icons.chevronUp; size: Metrics.button24; enabled: row.place > 0; onClicked: row.move(row.place - 1) }
            IconButton { objectName: "slopDown"; tip: I18n.tr("Move down", I18n.rev); glyph: Icons.chevronDown; size: Metrics.button24; enabled: row.place < row.last; onClicked: row.move(row.place + 1) }
            IconButton { objectName: "slopRemove"; tip: I18n.tr("Take out", I18n.rev); glyph: Icons.x; size: Metrics.button24; onClicked: row.remove() }
        }
    }
}
