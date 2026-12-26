import QtQuick
import "../Theme"

// A button with text: "primary" in the accent, "secondary" on a field, or
// "ghost": no fill until the pointer is over it, 28 high, as a panel's
// footer has them (design/03 QueueFooter). "backdrop" is "secondary" on a
// dark backdrop, the album header's: white ink on a faint white field in
// every theme, as QBZ switches its header actions off the theme there
// (`AlbumView.qml:304`, `hdrOverlay`). `compact` makes it a 22 high chip
// with a small label, as a record's genres and label in its header.
Rectangle {
    id: root

    property string text
    property string glyph
    property string iconFamily
    // A glyph from the filled font: play, pause, a filled heart.
    property bool filled: false
    // The glyph after the words, as a step on in a wizard (Next with its arrow).
    property bool glyphAfter: false
    // "primary", "secondary", "ghost" or "backdrop".
    property string kind: "secondary"
    property bool compact: false
    property bool wrapText: false
    property real maximumWidth: Number.POSITIVE_INFINITY

    signal clicked()

    readonly property bool primary: kind === "primary"
    readonly property bool ghost: kind === "ghost"
    readonly property bool backdrop: kind === "backdrop"
    readonly property color ink: primary ? Theme.color.textOnAccent : backdrop ? Theme.color.backdropText
        : ghost ? Theme.color.textSecondary : Theme.color.textPrimary

    readonly property real horizontalPadding: ghost || compact ? Metrics.gap8 : Metrics.pillPadding
    // The glyph by whether there is one, not by `icon.visible`: a hidden pill
    // a screen measures with would leave it out.
    implicitWidth: label.implicitWidth + (root.glyph !== "" ? icon.width + Metrics.gap6 : 0) + horizontalPadding * 2 // derived: horizontal padding on both sides
    implicitHeight: wrapText ? Math.max(ghost ? Metrics.button28 : Metrics.pillHeight, label.implicitHeight + Metrics.gap8 * 2) // derived: vertical padding above and below wrapped text
        : compact ? Metrics.chipCompact : ghost ? Metrics.button28 : Metrics.pillHeight
    width: Math.min(implicitWidth, maximumWidth)
    opacity: enabled ? 1 : Metrics.disabledOpacity
    radius: ghost && !compact ? Metrics.radiusControl : height / 2 // derived: a pill
    color: ghost ? (area.containsMouse ? Theme.color.stateHover : "transparent")
         : backdrop ? (area.containsMouse ? Theme.color.backdropFillHover : Theme.color.backdropFill)
         : !primary ? (area.containsMouse ? Theme.color.stateSelected : Theme.color.fillField)
         : area.pressed ? Theme.color.accentPressed
         : area.containsMouse ? Theme.color.accentHover : Theme.color.accent

    Row {
        id: row
        anchors.centerIn: parent
        spacing: Metrics.gap6
        layoutDirection: root.glyphAfter ? Qt.RightToLeft : Qt.LeftToRight

        Icon {
            id: icon
            anchors.verticalCenter: parent.verticalCenter
            visible: root.glyph !== ""
            glyph: root.glyph
            filled: root.filled
            iconFamily: root.iconFamily
            size: root.compact ? Metrics.iconXs : Metrics.iconSm
            color: root.ink
        }

        Text {
            id: label
            anchors.verticalCenter: parent.verticalCenter
            width: Math.max(0, root.width - root.horizontalPadding * 2 - (root.glyph !== "" ? icon.width + Metrics.gap6 : 0)) // derived: the label between its padding and optional icon
            wrapMode: root.wrapText ? Text.WrapAtWordBoundaryOrAnywhere : Text.NoWrap
            elide: root.wrapText ? Text.ElideNone : Text.ElideRight
            text: root.text
            textFormat: Text.PlainText
            font.pointSize: root.compact ? Type.label : root.ghost ? Type.small : Type.body
            font.weight: root.primary ? Type.semibold : Type.medium
            color: root.ink
        }
    }

    // Tab reaches it, and Space or Enter presses it, as QBZ's buttons.
    activeFocusOnTab: enabled
    Keys.onPressed: (event) => {
        if (root.enabled && (event.key === Qt.Key_Space || event.key === Qt.Key_Return || event.key === Qt.Key_Enter)) {
            // Held, it presses once and keeps what it repeats.
            if (!event.isAutoRepeat)
                root.clicked()
            event.accepted = true
        }
    }
    FocusRing { onAccent: root.primary }

    MouseArea {
        id: area
        cursorShape: Qt.PointingHandCursor
        anchors.fill: parent
        hoverEnabled: true
        onClicked: root.clicked()
    }
}
