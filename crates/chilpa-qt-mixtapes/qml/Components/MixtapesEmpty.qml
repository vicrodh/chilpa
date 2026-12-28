import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// Collections before there is one: what they are for and the one way to begin.
Column {
    id: empty
    signal begun()
    spacing: Metrics.gap12

    Rectangle {
        anchors.horizontalCenter: parent.horizontalCenter
        width: Metrics.sceneHeroFlag; height: width
        radius: Metrics.radiusCard
        color: Theme.color.fillField
        Icon { anchors.centerIn: parent; glyph: Icons.stack2; size: Metrics.sceneLoadingIcon; color: Theme.color.textTertiary }
    }
    Text {
        objectName: "mixtapesNone"
        width: parent.width
        topPadding: Metrics.gap4
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WordWrap
        text: I18n.tr("No collections yet", I18n.rev)
        font.pointSize: Type.titleSmall
        font.weight: Type.semibold
        color: Theme.color.textPrimary
    }
    Text {
        width: parent.width
        bottomPadding: Metrics.gap4
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WordWrap
        text: I18n.tr("Albums, tracks and playlists from any source, in your own order.", I18n.rev)
        font.pointSize: Type.body
        color: Theme.color.textSecondary
    }
    PillButton {
        objectName: "mixtapesFirst"
        anchors.horizontalCenter: parent.horizontalCenter
        kind: "primary"
        glyph: Icons.plus
        text: I18n.tr("New collection", I18n.rev)
        onClicked: empty.begun()
    }
}
