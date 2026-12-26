import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../Theme"

// The cover as it is, in each layout its pictures are enough for.
Grid {
    id: root
    // `[{ layout, scene }]`, as `CoverMaker.looks` gives them.
    property var looks: []
    property string layout
    signal picked(string layout)
    readonly property var names: ({
        grid: I18n.tr("Grid", I18n.rev), wall: I18n.tr("Wall", I18n.rev), lead: I18n.tr("Lead", I18n.rev), strips: I18n.tr("Strips", I18n.rev),
        fan: I18n.tr("Fan", I18n.rev), records: I18n.tr("Records", I18n.rev), full: I18n.tr("Full", I18n.rev), type: I18n.tr("Title only", I18n.rev)
    })

    columns: CoverSizes.looksAcross
    spacing: Metrics.gap8
    Repeater {
        model: root.looks.length
        Pick {
            id: look
            objectName: "coverLook"
            required property int index
            readonly property var offered: root.looks[index] || null
            width: Math.floor((root.width - root.spacing * (root.columns - 1)) / root.columns)
            height: face.height + word.implicitHeight + Metrics.gap6 * 2 + Metrics.gap4 // derived: the face, its name and the room around them
            chosen: offered !== null && offered.layout === root.layout
            Accessible.name: word.text
            onPicked: if (offered) root.picked(offered.layout)
            CoverDrawing {
                id: face
                anchors.horizontalCenter: parent.horizontalCenter
                y: Metrics.gap6
                width: Math.min(CoverSizes.look, look.width - Metrics.gap8)
                height: width
                scene: look.offered ? look.offered.scene : null
            }
            Text {
                id: word
                anchors { left: parent.left; right: parent.right; top: face.bottom; topMargin: Metrics.gap4; leftMargin: Metrics.gap4; rightMargin: Metrics.gap4 }
                horizontalAlignment: Text.AlignHCenter
                elide: Text.ElideRight
                text: look.offered ? root.names[look.offered.layout] : ""
                font.pointSize: Type.meta
                font.weight: Type.medium
                color: look.chosen ? Theme.color.textPrimary : Theme.color.textSecondary
            }
        }
    }
}
