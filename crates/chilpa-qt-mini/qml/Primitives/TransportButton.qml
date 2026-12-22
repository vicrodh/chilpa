import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// A button of the mini player's footer (02-mini §1.5, QBZ's TBtn): a disc
// that fills under the pointer, its glyph at idle strength until it is
// active or pointed. The glyph's color does not look at `able`, as QBZ's
// does not: only the whole button's opacity says it cannot be used.
Rectangle {
    id: button

    property string glyph
    property bool filled: false
    property int iconSize: Metrics.iconMd
    // The square's edge; the radius is half of it, so the fill is a disc.
    property int side: Metrics.button30
    property bool active: false
    // White glyphs over the dynamic background on a dark theme.
    property bool lightForeground: false
    // `enabled` is the item's own and would disarm the subtree.
    property bool able: true
    // A write on its way: the glyph gives its place to the turning mark, and
    // a click waits. The clock is only held while it turns.
    property bool busy: false
    property QtObject clock: null
    // What an active glyph is drawn in: a heart takes the favorite's.
    property color activeColor: Theme.color.accent
    readonly property color glyphColor: button.active ? button.activeColor : button.lightForeground ? Theme.color.miniGlyphOnBackdrop : Theme.color.textPrimary

    signal clicked()

    width: side
    height: side
    radius: side / 2 // derived: a disc
    antialiasing: true
    opacity: able ? 1 : Card.disabled
    color: area.containsMouse && able ? Theme.color.miniHover : "transparent"

    Text {
        visible: !button.busy
        text: button.glyph
        font.family: button.filled ? Icons.filled : Icons.outline
        font.pixelSize: button.iconSize
        width: button.iconSize
        height: button.iconSize
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        // Pixel-snapped, so a glyph of an odd size is not blurred.
        x: Math.round((button.width - width) / 2) // derived: centered
        y: Math.round((button.height - height) / 2) // derived: centered
        color: button.glyphColor
        opacity: button.active || area.containsMouse ? 1 : Card.idleGlyph
    }

    Loader {
        objectName: "transportBusy"
        anchors.centerIn: parent
        active: button.busy && button.visible
        sourceComponent: BusyMark { clock: button.clock; size: button.iconSize; color: button.glyphColor }
    }

    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: !button.able ? Qt.ArrowCursor : button.busy ? Qt.BusyCursor : Qt.PointingHandCursor
        onClicked: if (button.able && !button.busy) button.clicked()
    }
}
