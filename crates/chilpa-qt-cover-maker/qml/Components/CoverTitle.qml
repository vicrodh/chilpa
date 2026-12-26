import QtQuick

// The title of a cover and what it sits on: a band, a veil, or a fade of
// the cover's own color. Every measure of `title` is a part of `side`.
Item {
    id: root
    required property var title
    required property var scene
    required property real side
    anchors.fill: parent

    Rectangle {
        readonly property string fill: root.title.fill
        visible: fill !== "none"
        y: root.title.fill_y * root.side
        width: parent.width
        height: root.title.fill_h * root.side
        color: fill === "band" ? root.scene.bg : fill === "veil" ? root.scene.veil : "transparent"
        gradient: fill === "fade_up" ? up : fill === "fade_down" ? down : null
        Gradient {
            id: up
            GradientStop { position: 0; color: root.scene.clear }
            GradientStop { position: 0.45; color: root.scene.soft }
            GradientStop { position: 0.92; color: root.scene.bg }
        }
        Gradient {
            id: down
            GradientStop { position: 0.08; color: root.scene.bg }
            GradientStop { position: 0.55; color: root.scene.soft }
            GradientStop { position: 1; color: root.scene.clear }
        }
    }
    Column {
        id: block
        objectName: "coverTitle"
        readonly property real room: root.side * 0.86
        // A face wider than the scene counted on is drawn smaller, never cut.
        scale: Math.min(1, room / Math.max(1, implicitWidth))
        transformOrigin: root.title.centered ? Item.Center : Item.Left
        x: root.title.centered ? (root.side - implicitWidth) / 2 : root.side * 0.07
        y: root.title.y * root.side
        Repeater {
            model: root.title.lines
            Text {
                required property string modelData
                readonly property real em: Math.max(1, root.title.size * root.side)
                anchors.horizontalCenter: root.title.centered ? parent.horizontalCenter : undefined
                height: root.title.size * root.title.line * root.side // derived: the line's own share of the cover
                verticalAlignment: Text.AlignVCenter
                text: modelData
                textFormat: Text.PlainText
                // Drawn as shapes: the screen's own smoothing would leave colored edges in the file.
                renderType: Text.CurveRendering
                color: root.scene.ink
                font.family: CoverFonts.family(root.title.font)
                font.weight: CoverFonts.weight(root.title.font)
                font.pixelSize: em
                font.letterSpacing: root.title.spacing * em // derived: a share of the letter
            }
        }
    }
}
