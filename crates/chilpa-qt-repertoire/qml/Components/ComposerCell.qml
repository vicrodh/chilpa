import QtQuick
import QtQuick.Controls.Basic
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// A person in a section: the round portrait, the name and a line under it,
// the years of a composer or what a performer recorded.
Button {
    id: cell
    property var entry: ({})
    property string detail: entry.years || ""
    property bool activeImages: true
    function initials() { return (entry.name || "").split(/\s+/).filter(Boolean).slice(0, 2).map(word => word[0]).join("").toUpperCase() }
    padding: Metrics.gap8
    // The portrait lines up with the heading; what lights up reaches past it.
    leftPadding: 0
    leftInset: -Metrics.gap8
    rightInset: Metrics.gap8
    hoverEnabled: true
    Accessible.name: entry.name || ""
    Accessible.description: detail
    Keys.onReturnPressed: clicked()
    Keys.onEnterPressed: clicked()
    HoverHandler { cursorShape: Qt.PointingHandCursor }
    background: Rectangle {
        radius: Metrics.radiusCard
        color: cell.down ? Theme.color.stateSelected : cell.hovered ? Theme.color.stateHover : "transparent"
        FocusRing { control: parent; visible: cell.visualFocus }
    }
    contentItem: Item {
        ArtistPortrait {
            id: portrait
            objectName: "periodPortrait"
            anchors.verticalCenter: parent.verticalCenter
            width: Metrics.artRecord
            height: width
            radius: width / 2 // derived: a circular portrait
            chosen: cell.entry.portrait || ""
            name: cell.entry.name || ""
            activeImages: cell.activeImages
            Text { anchors.centerIn: parent; visible: !portrait.ready; text: cell.initials(); textFormat: Text.PlainText; color: Theme.color.textSecondary; font.pointSize: Type.body }
        }
        Column {
            anchors.left: portrait.right
            anchors.leftMargin: Metrics.gap12
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: Metrics.gap2
            Text {
                width: parent.width
                text: cell.entry.name || ""
                textFormat: Text.PlainText
                wrapMode: Text.WordWrap
                maximumLineCount: 2
                elide: Text.ElideRight
                font.pointSize: Type.body
                font.weight: Type.semibold
                color: Theme.color.textPrimary
            }
            Text {
                width: parent.width
                visible: text !== ""
                text: cell.detail
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.pointSize: Type.meta
                color: Theme.color.textSecondary
            }
        }
    }
}
