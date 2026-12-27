import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/LocalPaths.js" as LocalPaths
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// One cover inside a made one: a square, a leaning strip, a card or a record
// with the cover for its label. Every measure of `tile` is a part of `side`.
Item {
    id: root
    required property var tile
    required property var scene
    required property real side
    readonly property bool disc: tile.shape === "disc"
    readonly property bool raised: disc || tile.shape === "card"
    readonly property real corner: disc ? width / 2 : tile.shape === "card" ? side * 0.012 : 0 // derived: a circle, and a card's corner
    // True once it has its picture, or will never have one.
    readonly property bool settled: image.status === Image.Ready || image.status === Image.Error || image.status === Image.Null

    x: tile.x * side
    y: tile.y * side
    width: tile.w * side
    height: tile.h * side
    transform: Rotation { origin.x: root.width / 2; origin.y: root.height * 1.45; angle: root.tile.turn } // derived: a hand's wrist, below the cards

    Shadow {
        visible: root.raised && image.status === Image.Ready
        anchors.fill: parent
        radius: root.corner
        offset.y: root.side * 0.011
        blur: root.side * 0.048
        color: root.scene.shadow
    }
    Image {
        id: image
        objectName: "tileImage"
        // Asked of the covers' provider at the size drawn, a step at a time.
        readonly property int decode: Math.min(1024, Math.ceil(Math.max(root.width, root.height) * Screen.devicePixelRatio / 128) * 128)
        anchors.fill: parent
        visible: !effect.visible && status === Image.Ready
        source: "image://cover/" + decode + "/" + encodeURIComponent(LocalPaths.toUrl(root.tile.cover))
        asynchronous: true
        fillMode: Image.PreserveAspectCrop
        mipmap: true
        sourceSize.width: decode
        sourceSize.height: decode
    }
    // Qt's software renderer draws no shader: there the cover shows square.
    ShaderEffect {
        id: effect
        anchors.fill: parent
        visible: GraphicsInfo.api !== GraphicsInfo.Software && GraphicsInfo.api !== GraphicsInfo.Null && image.status === Image.Ready
        property variant source: image
        property real corner: root.corner
        property real slant: root.tile.shape === "slanted" ? 0.45 : 0
        property real aim: root.tile.focus
        property size dims: Qt.size(width, height)
        property size sourceDims: Qt.size(image.implicitWidth, image.implicitHeight)
        property real finish: Math.max(0, ["original", "mono", "duotone", "faded"].indexOf(root.scene.finish))
        property color dark: root.scene.dark
        property color light: root.scene.light
        vertexShader: "../../assets/shaders/tile.vert.qsb"
        fragmentShader: "../../assets/shaders/tile.frag.qsb"
    }
    Rectangle {
        visible: root.disc && image.status === Image.Ready
        anchors.centerIn: parent
        width: root.width * 0.18 // derived: a record's hole
        height: width
        radius: width / 2 // derived: a circle
        color: root.scene.hot
        Rectangle {
            anchors.centerIn: parent
            width: parent.width - root.width * 0.11 // derived: the ring on both sides
            height: width
            radius: width / 2 // derived: a circle
            color: root.scene.bg
        }
    }
}
