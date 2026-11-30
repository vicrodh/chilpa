import QtQuick
import QtQuick.Controls.Basic
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// The last requests, kept by the plugin on this computer, one row each:
// its name, whether its list was saved and when, where from, and what it
// asked on hover. Run again asks the model again; Open shows the list it
// made, without asking.
Column {
    id: recent
    // [{id, title, mode, count, from, prompt, created_at, outcome, playlist}]
    property var entries: []
    // The sources a request may come from: [{id, name}].
    property var sources: []
    signal again(var entry)
    signal open(string id)
    signal forget(string id)

    function kind(mode) {
        return mode === "songs" ? I18n.tr("Songs", I18n.rev) : mode === "albums" ? I18n.tr("Albums", I18n.rev) : I18n.tr("Playlist", I18n.rev)
    }
    function outcome(entry) {
        return entry.outcome === "saved" ? I18n.tr("Playlist saved", I18n.rev) : entry.outcome === "stopped" ? I18n.tr("Stopped", I18n.rev)
            : entry.outcome === "refused" ? I18n.tr("Not a list", I18n.rev) : entry.mode === "playlist" ? I18n.tr("Not saved yet", I18n.rev) : ""
    }
    function where(from) {
        if (!from || from.kind === "library") return I18n.tr("My library", I18n.rev)
        if (from.kind === "any") return I18n.tr("Any of my sources", I18n.rev)
        const name = id => (sources.find(source => source.id === id) || { name: id }).name
        const ids = from.kind === "sources" ? from.sources || [] : [from.source || ""]
        return (from.library ? [I18n.tr("My library", I18n.rev)] : []).concat(ids.map(name)).join(", ")
    }
    function when(seconds) {
        if (!(Number(seconds) > 0)) return ""
        const date = new Date(Number(seconds) * 1000) // derived: seconds to milliseconds
        const today = new Date().toDateString() === date.toDateString()
        return today ? date.toLocaleTimeString(Qt.locale(), Locale.ShortFormat) : date.toLocaleDateString(Qt.locale(), Locale.ShortFormat)
    }

    spacing: Metrics.gap8

    // Deleted rows leave at once: the plugin's Recent follows a moment later.
    property var gone: []
    readonly property var shown: entries.filter(entry => gone.indexOf(entry.id) < 0)
    onEntriesChanged: gone = gone.filter(id => entries.some(entry => entry.id === id))
    signal clearAll()
    function remove(id) {
        gone = gone.concat([id])
        forget(id)
    }

    Item {
        width: recent.width
        height: Math.max(heading.implicitHeight, clear.implicitHeight)
        Row {
            spacing: Metrics.gap8
            anchors.verticalCenter: parent.verticalCenter
            Text { id: heading; text: I18n.tr("Recent", I18n.rev); color: Theme.color.textPrimary; font.pixelSize: Type.body; font.weight: Type.heading }
            Text { text: I18n.tr("Kept on this computer", I18n.rev); color: Theme.color.textTertiary; font.pixelSize: Type.small; anchors.baseline: heading.baseline }
        }
        PillButton {
            id: clear
            objectName: "slopClearRecent"
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            visible: recent.shown.length > 0
            kind: "ghost"
            glyph: Icons.trash
            text: I18n.tr("Clear history", I18n.rev)
            onClicked: recent.clearAll()
        }
    }
    Text {
        objectName: "slopRecentEmpty"
        visible: recent.shown.length === 0
        width: recent.width
        wrapMode: Text.WordWrap
        text: I18n.tr("Your requests show up here.", I18n.rev)
        color: Theme.color.textTertiary
        font.pixelSize: Type.row
    }
    // The requests as rows in a panel of their own that scrolls, so a long
    // Recent neither stretches the page nor hides below the player.
    Rectangle {
        objectName: "slopRecentPanel"
        visible: recent.shown.length > 0
        width: recent.width
        // As tall as its rows, up to recentRows of them; the rest scroll.
        height: Math.min(rows.contentHeight, rows.contentHeight / Math.max(1, rows.count) * SlopTheme.recentRows) + Metrics.hairline * 2 // derived: rows of one height, and the border above and below
        radius: Metrics.radiusCard
        color: Theme.color.surfacePanel
        border.color: Theme.color.strokeHairline
        clip: true
        ListView {
            id: rows
            objectName: "slopRecentRows"
            anchors { fill: parent; margins: Metrics.hairline }
            model: recent.shown
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ViewportScrollBar {}
            delegate: ListRowSurface {
                id: row
                required property var modelData
                required property int index
                objectName: "slopRecent" + index
                rowIndex: index
                hovered: pointer.hovered
                width: rows.width
                height: lines.implicitHeight + Metrics.gap8 * 2 // derived: padding above and below
                HoverHandler {
                    id: pointer
                    onHoveredChanged: if (hovered) TipState.show(I18n.trArgs("“{}”", [row.modelData.prompt], I18n.rev), row); else TipState.hide(row)
                }
                Component.onDestruction: TipState.hide(row)
                Column {
                    id: lines
                    anchors { left: parent.left; right: tools.left; leftMargin: Metrics.gap12; rightMargin: Metrics.gap8; verticalCenter: parent.verticalCenter }
                    spacing: Metrics.gap2
                    Text {
                        width: lines.width
                        elide: Text.ElideRight
                        text: row.modelData.title || row.modelData.prompt
                        color: Theme.color.textPrimary
                        font.pixelSize: Type.row
                        font.weight: Type.semibold
                    }
                    Row {
                        width: lines.width
                        spacing: Metrics.gap6
                        Text {
                            id: outcomeText
                            objectName: "slopRecentState" + row.index
                            text: [recent.outcome(row.modelData), recent.when(row.modelData.created_at)].filter(part => part !== "").join(" · ")
                            color: row.modelData.outcome === "saved" ? Theme.color.statusPositive : Theme.color.textTertiary
                            font.pixelSize: Type.small
                        }
                        Text {
                            objectName: "slopRecentWhere" + row.index
                            width: Math.max(0, lines.width - outcomeText.width - Metrics.gap6) // derived: what the state leaves
                            elide: Text.ElideRight
                            text: [recent.kind(row.modelData.mode), String(row.modelData.count), recent.where(row.modelData.from)].join(" · ")
                            color: Theme.color.textSecondary
                            font.pixelSize: Type.small
                        }
                    }
                }
                Row {
                    id: tools
                    anchors { right: parent.right; rightMargin: Metrics.gap8; verticalCenter: parent.verticalCenter }
                    spacing: Metrics.gap2
                    IconButton { objectName: "slopAgain" + row.index; glyph: Icons.refresh; tip: I18n.tr("Run again", I18n.rev); onClicked: recent.again(row.modelData) }
                    IconButton {
                        objectName: "slopOpen" + row.index
                        visible: row.modelData.outcome === "saved" || row.modelData.outcome === "kept"
                        glyph: Icons.eye
                        tip: I18n.tr("Open", I18n.rev)
                        onClicked: recent.open(row.modelData.id)
                    }
                    IconButton { objectName: "slopDelete" + row.index; glyph: Icons.trash; tip: I18n.tr("Delete", I18n.rev); onClicked: recent.remove(row.modelData.id) }
                }
            }
        }
    }
}
