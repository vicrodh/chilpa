import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../Theme"

// The cover as it is, in each of the ways it can be: the layouts its
// pictures are enough for, or the designs behind a title alone.
Grid {
    id: root
    // `[{ layout, scene }]`, as `CoverMaker.looks` gives them; `field` is
    // what each says it is, and `chosen` the one in use.
    property var looks: []
    property string field: "layout"
    property string chosen
    property string face: "coverLook"
    signal picked(string look)
    property var names: ({
        grid: I18n.tr("Grid", I18n.rev), wall: I18n.tr("Wall", I18n.rev), lead: I18n.tr("Lead", I18n.rev), strips: I18n.tr("Strips", I18n.rev),
        fan: I18n.tr("Fan", I18n.rev), records: I18n.tr("Records", I18n.rev), full: I18n.tr("Full", I18n.rev), type: I18n.tr("Title only", I18n.rev)
    })

    columns: CoverSizes.looksAcross
    spacing: Metrics.gap8
    Repeater {
        model: root.looks.length
        Pick {
            id: look
            objectName: root.face
            required property int index
            readonly property var offered: root.looks[index] || null
            width: Math.floor((root.width - root.spacing * (root.columns - 1)) / root.columns)
            height: drawing.height + word.implicitHeight + Metrics.gap6 * 2 + Metrics.gap4 // derived: the face, its name and the room around them
            readonly property string what: offered !== null ? offered[root.field] : ""
            chosen: what !== "" && what === root.chosen
            Accessible.name: word.text
            onPicked: if (what !== "") root.picked(what)
            CoverDrawing {
                id: drawing
                anchors.horizontalCenter: parent.horizontalCenter
                y: Metrics.gap6
                width: Math.min(CoverSizes.look, look.width - Metrics.gap8)
                height: width
                scene: look.offered ? look.offered.scene : null
            }
            Text {
                id: word
                anchors { left: parent.left; right: parent.right; top: drawing.bottom; topMargin: Metrics.gap4; leftMargin: Metrics.gap4; rightMargin: Metrics.gap4 }
                horizontalAlignment: Text.AlignHCenter
                elide: Text.ElideRight
                text: root.names[look.what] || ""
                font.pointSize: Type.meta
                font.weight: Type.medium
                color: look.chosen ? Theme.color.textPrimary : Theme.color.textSecondary
            }
        }
    }
}
