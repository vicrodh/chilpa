import QtQuick
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// The last requests, kept by the plugin on this computer: each with what
// it asked, where from, whether its list was saved, and the way back to
// it. Run again asks the model again; Open shows the list it made,
// without asking.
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

    // Deleted cards leave at once: the plugin's Recent follows a moment later.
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
    Repeater {
        model: recent.shown
        delegate: Rectangle {
            id: card
            required property var modelData
            required property int index
            objectName: "slopRecent" + index
            width: recent.width
            height: body.implicitHeight + Metrics.gap12 * 2 // derived: padding above and below
            radius: Metrics.radiusCard
            color: Theme.color.surfacePanel
            border.color: Theme.color.strokeHairline
            Column {
                id: body
                anchors { left: parent.left; right: parent.right; top: parent.top; margins: Metrics.gap12 }
                spacing: Metrics.gap4
                Text {
                    width: body.width
                    elide: Text.ElideRight
                    text: card.modelData.title || card.modelData.prompt
                    color: Theme.color.textPrimary
                    font.pixelSize: Type.body
                    font.weight: Type.semibold
                }
                Text {
                    width: body.width
                    elide: Text.ElideRight
                    maximumLineCount: 1
                    text: I18n.trArgs("“{}”", [card.modelData.prompt], I18n.rev)
                    color: Theme.color.textSecondary
                    font.pixelSize: Type.row
                }
                Text {
                    width: body.width
                    elide: Text.ElideRight
                    objectName: "slopRecentWhere" + card.index
                    text: [recent.kind(card.modelData.mode), String(card.modelData.count), recent.where(card.modelData.from)].join(" · ")
                    color: Theme.color.textSecondary
                    font.pixelSize: Type.row
                }
                Text {
                    objectName: "slopRecentState" + card.index
                    width: body.width
                    elide: Text.ElideRight
                    text: [recent.outcome(card.modelData), recent.when(card.modelData.created_at)].filter(part => part !== "").join(" · ")
                    color: card.modelData.outcome === "saved" ? Theme.color.statusPositive : Theme.color.textTertiary
                    font.pixelSize: Type.small
                }
                Item {
                    width: body.width
                    height: actions.implicitHeight
                    Row {
                        id: actions
                        spacing: Metrics.gap4
                        PillButton { objectName: "slopAgain" + card.index; kind: "ghost"; glyph: Icons.refresh; text: I18n.tr("Run again", I18n.rev); onClicked: recent.again(card.modelData) }
                        PillButton {
                            objectName: "slopOpen" + card.index
                            kind: "ghost"
                            visible: card.modelData.outcome === "saved" || card.modelData.outcome === "kept"
                            text: I18n.tr("Open", I18n.rev)
                            onClicked: recent.open(card.modelData.id)
                        }
                    }
                    IconButton {
                        objectName: "slopDelete" + card.index
                        anchors.right: parent.right
                        anchors.verticalCenter: actions.verticalCenter
                        tip: I18n.tr("Delete", I18n.rev)
                        glyph: Icons.trash
                        onClicked: recent.remove(card.modelData.id)
                    }
                }
            }
        }
    }
}
