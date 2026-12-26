import QtQuick
import "../Theme"

// An input with a search icon, a placeholder, a shortcut hint and a clear
// button (design/03 SearchField); `backdrop` sets it on the album header's.
Rectangle {
    id: root

    property alias text: input.text
    property alias maximumLength: input.maximumLength
    property string placeholder
    property string shortcut
    readonly property alias editing: input.activeFocus
    property bool backdrop: false
    // Who hears the keys before the field does: the list it searches.
    property list<Item> keysFirst
    readonly property color muted: backdrop ? Theme.color.backdropTextMuted : Theme.color.textTertiary

    signal accepted()
    // Up and Down, for a list of results to follow; Esc.
    signal stepped(int by)
    signal escaped()
    // The clear button was pressed.
    signal cleared()

    function focusInput() {
        input.forceActiveFocus()
        input.selectAll()
    }
    function release() {
        input.focus = false
    }

    implicitHeight: Metrics.fieldHeight
    radius: Metrics.radiusControl
    color: backdrop ? Theme.color.backdropFill : Theme.color.fillField
    border.width: input.activeFocus ? Metrics.focusRing : 0
    border.color: Theme.color.accent

    Icon {
        id: lens
        anchors.left: parent.left
        anchors.leftMargin: Metrics.fieldPadding
        anchors.verticalCenter: parent.verticalCenter
        glyph: Icons.search
        size: Metrics.iconSm
        color: root.muted
    }

    TextInput {
        id: input
        anchors.left: lens.right
        anchors.leftMargin: Metrics.gap6
        anchors.right: tail.left
        anchors.rightMargin: Metrics.gap6
        anchors.verticalCenter: parent.verticalCenter
        clip: true
        font.pointSize: Type.body
        color: root.backdrop ? Theme.color.backdropText : Theme.color.textPrimary
        selectionColor: Theme.color.rowSelected
        // In the Tab order as it is drawn. Escape empties it and gives the
        // keyboard back, as QBZ's search boxes, and says so.
        activeFocusOnTab: root.enabled
        onAccepted: root.accepted()
        Keys.forwardTo: root.keysFirst
        Keys.onUpPressed: root.stepped(-1)
        Keys.onDownPressed: root.stepped(1)
        Keys.onEscapePressed: {
            input.text = ""
            root.escaped()
            root.release()
        }

        Text {
            anchors.fill: parent
            visible: input.text === ""
            text: root.placeholder
            font: input.font
            color: root.muted
            elide: Text.ElideRight
        }
    }

    Item {
        id: tail
        anchors.right: parent.right
        anchors.rightMargin: Metrics.fieldPadding
        anchors.verticalCenter: parent.verticalCenter
        width: input.text === "" ? hint.implicitWidth : Metrics.iconSm
        height: parent.height

        Text {
            id: hint
            anchors.verticalCenter: parent.verticalCenter
            visible: input.text === ""
            text: root.shortcut
            font.pointSize: Type.micro
            color: root.muted
        }

        Icon {
            anchors.verticalCenter: parent.verticalCenter
            visible: input.text !== ""
            glyph: Icons.x
            size: Metrics.iconSm
            color: root.muted

            MouseArea {
                cursorShape: Qt.PointingHandCursor
                anchors.fill: parent
                onClicked: {
                    input.text = ""
                    root.cleared()
                }
            }
        }
    }
}
