import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// A mood with too little music to play yet, in the place its card will have.
Item {
    id: empty
    property string name
    property string detail
    implicitWidth: CardLayout.cardWidth
    implicitHeight: width + Metrics.cardTextGap + Metrics.cardTextHeight
    Accessible.role: Accessible.StaticText
    Accessible.name: detail === "" ? name : name + ", " + detail

    Rectangle {
        id: cover
        width: empty.width; height: width
        radius: Metrics.radiusCard
        color: Theme.color.stateHover
        Icon { anchors.centerIn: parent; glyph: Icons.waveSine; size: Metrics.iconPlay; color: Theme.color.textTertiary }
    }
    Column {
        anchors.top: cover.bottom
        anchors.topMargin: Metrics.cardTextGap
        width: empty.width
        Text {
            width: parent.width
            text: empty.name; textFormat: Text.PlainText; elide: Text.ElideRight
            font.pointSize: Type.body; font.weight: Type.medium
            color: Theme.color.textSecondary
        }
        Text {
            objectName: "emptyMoodDetail"
            width: parent.width
            text: empty.detail; textFormat: Text.PlainText; elide: Text.ElideRight
            font.pointSize: Type.meta
            color: Theme.color.textTertiary
        }
    }
}
