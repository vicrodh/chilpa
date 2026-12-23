import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// Beside the rows: follow what plays, and back to the top.
Column {
    id: actions
    property bool following: false
    property bool playing: false
    property bool filled: false
    signal focusPlaying()
    signal backToTop()
    spacing: Metrics.gap6
    Rectangle {
        width: Metrics.queueViewportAction
        height: width
        radius: Metrics.radiusItem
        color: Theme.ambient ? Theme.color.ambientRaised : Theme.color.surfaceRaised
        border.width: 1
        border.color: actions.following ? Theme.color.accent : Theme.color.strokeHairline
        IconButton {
            objectName: "queueFocusPlaying"
            anchors.fill: parent
            size: Metrics.queueViewportAction
            glyph: Icons.disc
            checked: actions.following
            enabled: actions.playing
            tip: I18n.tr("Focus on playing", I18n.rev)
            onClicked: actions.focusPlaying()
        }
    }
    Rectangle {
        width: Metrics.queueViewportAction
        height: width
        radius: Metrics.radiusItem
        color: Theme.ambient ? Theme.color.ambientRaised : Theme.color.surfaceRaised
        border.width: 1
        border.color: Theme.color.strokeHairline
        IconButton {
            objectName: "queueBackToTop"
            anchors.fill: parent
            size: Metrics.queueViewportAction
            glyph: Icons.chevronUp
            enabled: actions.filled
            tip: I18n.tr("Go to top", I18n.rev)
            onClicked: actions.backToTop()
        }
    }
}
