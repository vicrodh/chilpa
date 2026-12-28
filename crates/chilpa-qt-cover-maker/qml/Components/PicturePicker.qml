import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// The pictures a cover can be made of, each used one with its place in it.
// One pressed goes last or is left out; the last one left stays. The last
// place asks for one of the listener's own.
Flow {
    id: root
    property var pictures: []
    property var used: []
    signal changed(var used)
    signal addAsked()
    spacing: Metrics.gap6

    function toggle(picture) {
        if (!used.includes(picture)) changed(used.concat([picture]))
        else if (used.length > 1) changed(used.filter(other => other !== picture))
    }
    Repeater {
        model: root.pictures
        Pick {
            id: pick
            objectName: "coverPicture"
            required property string modelData
            readonly property int place: root.used.indexOf(modelData) + 1
            framed: false
            chosen: place > 0
            width: CoverSizes.picture
            height: CoverSizes.picture
            radius: Metrics.radiusRow
            tip: place > 0 ? I18n.tr("Leave this cover out", I18n.rev) : I18n.tr("Use this cover", I18n.rev)
            onPicked: root.toggle(modelData)
            ArtTile {
                anchors.fill: parent
                radius: pick.radius
                path: pick.modelData
                opacity: pick.place > 0 ? 1 : CoverSizes.leftOut
            }
            Rectangle {
                visible: pick.place > 0
                anchors { right: parent.right; bottom: parent.bottom; margins: Metrics.gap2 }
                width: Math.max(CoverSizes.mark, number.implicitWidth + Metrics.gap4)
                height: CoverSizes.mark
                radius: height / 2 // derived: a pill
                color: Theme.color.accent
                Text {
                    id: number
                    anchors.centerIn: parent
                    text: pick.place
                    font.pointSize: Type.micro
                    font.weight: Type.bold
                    color: Theme.color.textOnAccent
                }
            }
        }
    }
    Pick {
        objectName: "coverAdd"
        framed: false
        width: CoverSizes.picture
        height: CoverSizes.picture
        radius: Metrics.radiusRow
        tip: I18n.tr("Add an image", I18n.rev)
        onPicked: root.addAsked()
        Rectangle {
            anchors.fill: parent
            radius: parent.radius
            color: Theme.color.fillField
            Icon { anchors.centerIn: parent; glyph: Icons.photoPlus; color: Theme.color.textSecondary }
        }
    }
}
