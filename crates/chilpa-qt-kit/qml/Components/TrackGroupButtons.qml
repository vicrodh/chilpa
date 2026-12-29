import QtQuick
import "../Theme"
import "../Primitives"

// What the header of a group offers, only drawn: the list's one pointer
// lights a button and takes its click.
Row {
    id: buttons
    // Each as the list's pointer names it: 1 plays, 2 shuffles, 3 queues.
    property var actions: [1, 2, 3]
    property int size: Metrics.button30
    property int hovered: 0
    spacing: Metrics.gap4
    Repeater {
        model: buttons.actions
        Rectangle {
            required property int modelData
            width: buttons.size
            height: buttons.size
            radius: buttons.size
            color: buttons.hovered === modelData ? Theme.color.stateHover : Theme.color.fillField
            Icon {
                anchors.centerIn: parent
                glyph: [Icons.playerPlayFilled, Icons.arrowsShuffle, Icons.playlistAdd][modelData - 1]
                filled: modelData === 1
                size: buttons.size < Metrics.button30 ? Metrics.iconSm : Metrics.iconMd
                color: Theme.color.textPrimary
            }
        }
    }
}
