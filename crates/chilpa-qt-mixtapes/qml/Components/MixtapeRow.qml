import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/LocalPaths.js" as LocalPaths
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Theme/MixtapeItems.js" as MixtapeItems

// An item of a collection as a row: its place, its cover with play over it,
// its title over whose it is, and what is known of it, in the columns its
// page has room for. One that cannot be played is dimmed and says why; its
// menu still takes it out. The presses on its body are the page's
// (MixtapeRowsDrag), which also drags it.
Item {
    id: row
    property var entry: ({})
    property int number: 1
    property MixtapeColumns columns: null
    property bool selecting: false
    property bool selected: false
    // Where a record or a playlist can show its tracks: whether this one can,
    // and whether it does.
    property bool foldable: false
    property bool unfolded: false
    readonly property bool available: entry.available !== false
    readonly property bool pointed: hover.hovered || activeFocus
    signal opened()
    signal played()
    signal folded()
    signal menuAsked(real x, real y)
    implicitHeight: Metrics.rowPlaylist
    Accessible.role: Accessible.Button
    Accessible.name: [entry.title, entry.artist, entry.label, entry.source?.name, entry.why].filter(Boolean).join(", ")
    Accessible.focusable: true
    Accessible.focused: activeFocus
    Accessible.checkable: selecting
    Accessible.checked: selected
    Accessible.onPressAction: opened()

    // Whether a press there is for a control of its own.
    function controlAt(x, y) {
        return x >= more.x || fold.visible && x < fold.x + fold.width || play.active && x >= art.x && x < art.x + art.width && y >= art.y && y < art.y + art.height
    }
    onEntryChanged: if (TipState.target === row) hint()
    function hint() { if (hover.hovered && !available) TipState.show(entry.why || "", row, entry.id); else TipState.hide(row) }

    ListRowSurface { anchors.fill: parent; rowIndex: row.number - 1; radius: Metrics.radiusCard; hovered: row.pointed; selected: row.selected }
    IconButton {
        id: fold
        objectName: "mixtapeRowFold"
        // While they are chosen its place is the check's.
        visible: row.foldable && !row.selecting
        x: Metrics.gap4
        anchors.verticalCenter: parent.verticalCenter
        size: Metrics.button24
        glyph: row.unfolded ? Icons.chevronDown : Icons.chevronRight
        tip: row.unfolded ? I18n.tr("Hide tracks", I18n.rev) : I18n.tr("Show tracks", I18n.rev)
        onClicked: row.folded()
    }
    Item {
        id: body
        anchors.fill: parent
        opacity: row.available ? 1 : Metrics.disabledOpacity

        Text {
            visible: !row.selecting && !row.foldable
            anchors.right: art.left
            anchors.rightMargin: Metrics.gap12
            anchors.verticalCenter: parent.verticalCenter
            text: row.number
            font.pointSize: Type.meta
            font.features: { "tnum": 1 }
            color: Theme.color.textTertiary
        }
        Icon {
            objectName: "mixtapeRowCheck"
            visible: row.selecting
            anchors.right: art.left
            anchors.rightMargin: Metrics.gap12
            anchors.verticalCenter: parent.verticalCenter
            glyph: row.selected ? Icons.circleCheckFilled : Icons.circle
            filled: row.selected
            size: Metrics.iconMd
            color: row.selected ? Theme.color.accent : Theme.color.textSecondary
        }
        ArtTile {
            id: art
            objectName: "mixtapeRowArt"
            x: row.columns ? row.columns.lead - row.columns.gap - width : 0
            anchors.verticalCenter: parent.verticalCenter
            width: Metrics.artRow; height: width // derived: a square
            radius: Metrics.radiusRow
            tint: row.number
            source: LocalPaths.toUrl(row.entry.cover || "")
            fallbackGlyph: MixtapeItems.glyph(Icons, row.entry.kind)
        }
        Column {
            x: row.columns ? row.columns.lead : 0
            width: row.columns ? row.columns.title : 0
            anchors.verticalCenter: parent.verticalCenter
            spacing: Metrics.gap2
            Text {
                objectName: "mixtapeRowTitle"
                width: parent.width
                text: row.entry.title || ""
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.pointSize: Type.body
                font.weight: Type.medium
                color: Theme.color.textPrimary
            }
            Text {
                visible: text !== ""
                width: parent.width
                text: row.entry.artist || ""
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.pointSize: Type.meta
                color: Theme.color.textSecondary
            }
        }
        Cell { column: "kind"; objectName: "mixtapeRowKind"; text: row.entry.label || "" }
        SourceIcon {
            objectName: "mixtapeRowSource"
            readonly property real place: row.columns?.places.source ?? -1
            visible: place >= 0
            x: place
            anchors.verticalCenter: parent.verticalCenter
            sourceInfo: row.entry.source ? MixtapeItems.badge(row.entry.source) : ({})
            HoverHandler { onHoveredChanged: hovered && row.available ? TipState.show(row.entry.source.name, parent, row.entry.id) : TipState.hide(parent) }
        }
        QualityIcon {
            id: grade
            objectName: "mixtapeRowTier"
            readonly property real place: row.columns?.places.quality ?? -1
            visible: place >= 0 && tier > 0
            x: place
            anchors.verticalCenter: parent.verticalCenter
            tier: row.entry.quality?.tier || 0
        }
        Cell { column: "quality"; inset: grade.visible ? grade.width + Metrics.gap6 : 0; text: row.entry.quality?.label || "" }
        Cell { column: "tracks"; horizontalAlignment: Text.AlignRight; text: row.entry.kind === "track" ? "" : row.entry.tracks ?? "" }
        Cell { column: "year"; horizontalAlignment: Text.AlignRight; text: row.entry.year || "" }
    }
    Loader {
        id: play
        x: art.x; y: art.y; width: art.width; height: art.height
        // The pointer may be anywhere on the row, as on a track's.
        active: row.pointed && row.available && !row.selecting
        sourceComponent: Rectangle {
            objectName: "mixtapeRowPlay"
            radius: Metrics.radiusRow
            color: Theme.color.overlayScrim
            Icon { anchors.centerIn: parent; glyph: Icons.playerPlayFilled; filled: true; size: Metrics.iconNav; color: Theme.color.backdropText }
            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: row.played() }
        }
    }
    IconButton {
        id: more
        objectName: "mixtapeRowMore"
        anchors.right: parent.right
        anchors.rightMargin: Metrics.gap8
        anchors.verticalCenter: parent.verticalCenter
        size: Metrics.button32
        glyph: Icons.dotsVertical
        tip: I18n.tr("More actions", I18n.rev)
        onClicked: { const at = more.mapToItem(row, more.width - Metrics.menuWidth, more.height + Metrics.gap4); row.menuAsked(at.x, at.y) }
    }
    FocusRing { radius: Metrics.radiusCard }
    HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor; onHoveredChanged: row.hint() }
    TapHandler { acceptedButtons: Qt.RightButton; onTapped: point => row.menuAsked(point.position.x, point.position.y) }

    component Cell: Text {
        property string column
        property real inset: 0
        readonly property real place: row.columns?.places[column] ?? -1
        visible: place >= 0
        x: place + inset
        width: Math.max(0, (row.columns?.widthOf(column) ?? 0) - inset)
        anchors.verticalCenter: parent.verticalCenter
        textFormat: Text.PlainText
        elide: Text.ElideRight
        font.pointSize: Type.meta
        font.features: { "tnum": 1 }
        color: Theme.color.textSecondary
    }
}
