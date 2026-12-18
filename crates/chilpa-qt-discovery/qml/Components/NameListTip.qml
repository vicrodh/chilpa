import QtQuick
import QtQuick.Controls.Basic
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// Every name of a credit a row had to cut short, in a small popup under it.
// Each name is a button that says which one was chosen; the close button, Esc
// and a click outside shut it, and none of them chooses anything.
Popup {
    id: root
    PopupInput { surface: root }

    property var names: []
    property string title
    // What the popup hangs from: it opens under this item, inside the window.
    property Item anchor: null
    signal chosen(string name)

    parent: Overlay.overlay
    modal: false
    focus: true
    dim: false
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnReleaseOutside
    padding: Metrics.gap8
    margins: Metrics.spaceWindow
    readonly property real listLimit: Metrics.menuItem * 8 // derived: eight rows, then it scrolls
    implicitWidth: Math.min(Metrics.menuMaxWidth, Math.max(Metrics.menuWidth, widest + padding * 2 + Metrics.gap16)) // derived: padding and the row inset
    property real widest: 0
    TextMetrics { id: measure; font.pointSize: Type.body }
    onNamesChanged: {
        let width = 0
        for (const name of names) { measure.text = name; width = Math.max(width, measure.width) }
        widest = width
    }
    onAboutToShow: {
        TipState.hide(TipState.target)
        if (!anchor || !parent) return
        const at = anchor.mapToItem(parent, 0, anchor.height + Metrics.gap4)
        x = Math.max(margins, Math.min(at.x, parent.width - implicitWidth - margins))
        y = at.y
    }

    background: Item {
        Hold {}
        Shadow { anchors.fill: panel; radius: panel.radius; offset.y: Metrics.shadowElevatedY; blur: Metrics.shadowElevatedBlur; color: Theme.color.shadowElevated }
        Shadow { anchors.fill: panel; radius: panel.radius; offset.y: Metrics.shadowKeyY; blur: Metrics.shadowKeyBlur; color: Theme.color.shadowElevatedKey }
        Rectangle { id: panel; anchors.fill: parent; radius: Metrics.radiusMenu; color: Theme.color.surfaceRaised; Edge {} }
    }

    contentItem: Column {
        spacing: Metrics.gap4
        Item {
            width: parent.width
            height: Metrics.button26
            Text {
                objectName: "nameTipTitle"
                anchors.left: parent.left; anchors.leftMargin: Metrics.gap8
                anchors.right: closeButton.left; anchors.verticalCenter: parent.verticalCenter
                text: root.title; elide: Text.ElideRight; textFormat: Text.PlainText
                font.pointSize: Type.small; color: Theme.color.textTertiary
            }
            IconButton {
                id: closeButton
                objectName: "nameTipClose"
                anchors.right: parent.right; anchors.verticalCenter: parent.verticalCenter
                size: Metrics.button26
                glyph: Icons.x
                tip: I18n.tr("Close", I18n.rev)
                onClicked: root.close()
            }
        }
        ListView {
            id: list
            objectName: "nameTipList"
            width: parent.width
            height: Math.min(contentHeight, root.listLimit)
            model: root.names; clip: true; interactive: contentHeight > height
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ViewportScrollBar { gutter: -Metrics.gap8 }
            delegate: Item {
                id: entry
                required property string modelData
                objectName: "nameTipEntry:" + modelData
                width: list.width; height: Metrics.menuItem
                Accessible.role: Accessible.Button
                Accessible.name: modelData
                Accessible.onPressAction: pick()
                activeFocusOnTab: true
                Keys.onReturnPressed: pick()
                Keys.onEnterPressed: pick()
                function pick() { root.close(); root.chosen(modelData) }
                Rectangle { anchors.fill: parent; radius: Metrics.radiusItem; color: area.containsMouse ? Theme.color.stateHover : "transparent" }
                FocusRing { visible: entry.activeFocus }
                Text {
                    anchors.fill: parent; leftPadding: Metrics.gap8; rightPadding: Metrics.gap8
                    verticalAlignment: Text.AlignVCenter
                    text: entry.modelData; textFormat: Text.PlainText; elide: Text.ElideRight
                    font.pointSize: Type.body; color: area.containsMouse ? Theme.color.accentHover : Theme.color.textPrimary
                }
                MouseArea { id: area; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: entry.pick() }
            }
        }
    }
}
