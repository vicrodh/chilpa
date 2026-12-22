import QtQuick
import "../Theme"

// A row of colors to pick one from (design/03, the accent's swatches): each
// a circle, the chosen one ringed. `colors` are what is drawn -- an empty one
// is the theme's own accent -- and `values` what is picked, in that order.
// A color written `light/dark` has a shade for each kind of theme. The value
// "own" is the user's color: a pencil until `value` is one that is not listed.
Row {
    id: swatches

    property var colors: []
    property var values: []
    property string value

    signal picked(string value)

    spacing: Metrics.gap8

    Repeater {
        model: swatches.colors

        Item {
            id: swatch
            required property int index
            required property var modelData
            readonly property bool own: swatches.values[index] === "own"
            readonly property bool chosen: own ? swatches.value !== "" && !swatches.values.includes(swatches.value) : swatches.values[index] === swatches.value
            readonly property var shades: String(modelData).split("/")
            readonly property color shade: own ? (chosen ? swatches.value : Theme.color.fillField)
                : modelData === "" ? Theme.color.accentBase : shades[Theme.dark ? shades.length - 1 : 0]

            objectName: "swatch"
            width: Metrics.button26
            height: Metrics.button26

            Rectangle {
                anchors.fill: parent
                radius: width / 2 // derived: a circle
                color: "transparent"
                border.width: swatch.chosen ? Metrics.focusRing : 0
                border.color: Theme.color.textPrimary
            }
            Rectangle {
                anchors.centerIn: parent
                width: parent.width - Metrics.gap6
                height: width
                radius: width / 2 // derived: a circle
                color: swatch.shade
            }
            Icon {
                anchors.centerIn: parent
                visible: swatch.own
                glyph: Icons.pencil
                size: Metrics.iconSm
                color: swatch.chosen ? Theme.color.textOnAccent : Theme.color.textSecondary
            }
            HoverHandler { cursorShape: Qt.PointingHandCursor }
            TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: swatches.picked(swatches.values[swatch.index]) }
        }
    }
}
