import QtQuick
import QtQuick.Controls.Basic
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// A panel that did not fit, folded to its title: pressing it brings the
// panel back, and closing it is still at hand.
Button {
    id: strip

    property string title
    signal closed()

    padding: 0
    horizontalPadding: 0
    implicitHeight: Metrics.panelHeader
    hoverEnabled: true
    Accessible.name: title
    Keys.onReturnPressed: clicked()
    Keys.onEnterPressed: clicked()
    HoverHandler { cursorShape: Qt.PointingHandCursor }
    background: Rectangle {
        color: strip.down ? Theme.color.stateSelected : strip.hovered ? Theme.color.stateHover : "transparent"
        radius: Metrics.radiusPanel
        FocusRing { control: parent; visible: strip.visualFocus }
        // A line sets it apart from what is over it and under it.
        Rectangle { width: parent.width; height: 1; visible: strip.y > 0; color: Theme.color.strokeHairline }
        Rectangle { objectName: "foldedEnd"; y: parent.height - 1; width: parent.width; height: 1; visible: !!strip.parent && strip.y + strip.height < strip.parent.height; color: Theme.color.strokeHairline }
    }
    contentItem: PanelHeader {
        objectName: "foldedHead"
        title: strip.title
        ruled: false
        Icon { anchors.verticalCenter: parent.verticalCenter; glyph: Icons.chevronUp; size: Metrics.iconSm; color: Theme.color.textTertiary }
        IconButton {
            objectName: "foldedClose"
            tip: I18n.tr("Close", I18n.rev)
            glyph: Icons.x
            size: Metrics.button26
            onClicked: strip.closed()
        }
    }
}
