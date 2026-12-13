import QtQuick
import app.chilpa.kit
import app.chilpa
import app.chilpa.tags
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// A record's tags as chips in its header, then a dashed chip to add one. A
// record's tag counts for every track on it.
Flow {
    id: line
    property double albumId: 0
    // White over the cover's darkened field, as the header around it.
    property bool contrasted: false
    readonly property string ids: JSON.stringify([albumId])
    readonly property var doc: albumId !== 0 ? JSON.parse(Tags.editor("album", ids, Tags.rev + I18n.rev) || "{}") : ({})
    // What its chips take on one line, for a row of chips that holds more than them.
    readonly property real naturalWidth: { let wide = -spacing; for (const chip of children) if (chip.visible && chip.implicitWidth > 0) wide += chip.implicitWidth + spacing; return Math.max(0, wide) }
    function edit() { Tags.edit("album", ids, true) }

    visible: albumId !== 0
    spacing: Metrics.gap6

    Repeater {
        model: line.doc.tags || []
        delegate: TagChip {
            required property var modelData
            label: modelData.label
            group: modelData.group
            removable: false
            compact: true
            contrasted: line.contrasted
        }
    }
    Rectangle {
        id: add
        objectName: "albumTagChip"
        readonly property color ink: line.contrasted ? Theme.color.backdropTextMuted : Theme.color.textSecondary
        implicitWidth: addRow.implicitWidth + Metrics.gap8 * 2 // derived: padding on both sides
        implicitHeight: Metrics.chipCompact
        radius: height / 2 // derived: a pill
        color: area.containsMouse ? (line.contrasted ? Theme.color.backdropFill : Theme.color.stateHover) : "transparent"
        onInkChanged: edge.requestPaint()
        activeFocusOnTab: true
        Keys.onPressed: (event) => {
            if (!event.isAutoRepeat && (event.key === Qt.Key_Space || event.key === Qt.Key_Return || event.key === Qt.Key_Enter)) {
                line.edit()
                event.accepted = true
            }
        }

        // A dashed edge: a tag that is not there yet.
        Canvas {
            id: edge
            anchors.fill: parent
            onWidthChanged: requestPaint()
            onHeightChanged: requestPaint()
            onPaint: {
                const ctx = getContext("2d")
                ctx.reset()
                const inset = Metrics.hairline / 2, round = (height - Metrics.hairline) / 2 // derived: the stroke inside the box, round ends
                ctx.strokeStyle = add.ink
                ctx.lineWidth = Metrics.hairline
                ctx.setLineDash([Metrics.gap4, Metrics.gap2])
                ctx.beginPath()
                ctx.roundedRect(inset, inset, width - Metrics.hairline, height - Metrics.hairline, round, round)
                ctx.stroke()
            }
        }
        Row {
            id: addRow
            anchors.centerIn: parent
            spacing: Metrics.gap4
            Icon { anchors.verticalCenter: parent.verticalCenter; glyph: Icons.plus; size: Metrics.iconXs; color: add.ink }
            Text { anchors.verticalCenter: parent.verticalCenter; text: I18n.tr("Tag", I18n.rev); font.pointSize: Type.label; font.weight: Type.medium; color: add.ink }
        }
        FocusRing {}
        MouseArea {
            id: area
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: line.edit()
        }
    }
}
