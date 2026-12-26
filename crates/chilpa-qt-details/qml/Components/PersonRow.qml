import QtQuick
import QtQuick.Controls.Basic
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// Someone in a record: the round portrait, the name and everything they did
// under it. It opens their page; without one it is only text.
Button {
    id: row

    property var person: ({})
    property bool activeImages: visible

    enabled: !!person.target
    padding: Metrics.gap6
    // The list sets a row's place, so the margins are inside it.
    leftInset: Metrics.gap4
    rightInset: Metrics.gap4
    leftPadding: Metrics.gap12
    rightPadding: Metrics.gap12
    implicitHeight: Math.max(portrait.height, said.implicitHeight) + topPadding + bottomPadding
    hoverEnabled: true
    Accessible.name: person.name || ""
    Accessible.description: person.roles || ""
    Keys.onReturnPressed: clicked()
    Keys.onEnterPressed: clicked()
    HoverHandler { cursorShape: Qt.PointingHandCursor }
    background: Rectangle {
        radius: Metrics.radiusControl
        color: row.down ? Theme.color.stateSelected : row.enabled && row.hovered ? Theme.color.stateHover : "transparent"
        FocusRing { control: parent; visible: row.visualFocus }
    }
    contentItem: Item {
        ArtistPortrait {
            id: portrait
            objectName: "personPortrait"
            anchors.verticalCenter: parent.verticalCenter
            width: Metrics.queueArt; height: width
            radius: width / 2 // derived: a circular portrait
            name: row.person.name || ""
            chosen: row.person.portrait || ""
            activeImages: row.activeImages
            Icon { anchors.centerIn: parent; visible: !portrait.ready; glyph: SourceGlyphs.musicArtist; iconFamily: SourceGlyphs.font; size: Metrics.iconMd; color: Theme.color.textTertiary }
        }
        Column {
            id: said
            anchors.left: portrait.right
            anchors.leftMargin: Metrics.gap10
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: Metrics.gap2
            Text {
                objectName: "personName"
                width: parent.width
                text: row.person.name || ""
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                maximumLineCount: 2
                elide: Text.ElideRight
                font.pointSize: Type.body
                color: Theme.color.textPrimary
            }
            Text {
                objectName: "personRoles"
                width: parent.width
                visible: text !== ""
                text: row.person.roles || ""
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                font.pointSize: Type.meta
                color: Theme.color.textSecondary
            }
        }
    }
}
