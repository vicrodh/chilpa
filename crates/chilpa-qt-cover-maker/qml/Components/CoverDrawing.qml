import QtQuick

// A made cover, drawn from its scene (`chilpa-cover-maker`) at any size: the
// dialog's preview, the looks it offers and the file all draw this.
Item {
    id: root
    property var scene: null
    readonly property var tiles: scene ? scene.tiles : []
    // True once every cover in it is drawn, or cannot be.
    property bool ready: false
    clip: true

    function settle() {
        let waiting = !scene || pieces.count !== tiles.length
        for (let i = 0; !waiting && i < pieces.count; ++i) {
            const piece = pieces.itemAt(i)
            waiting = !piece || (piece.item !== null && !piece.item.settled)
        }
        ready = !waiting
    }
    onSceneChanged: Qt.callLater(settle)

    Rectangle { anchors.fill: parent; visible: root.scene !== null; color: root.scene ? root.scene.bg : "transparent" }
    Rectangle {
        readonly property var circle: root.scene ? root.scene.circle : null
        visible: circle !== null
        x: circle ? circle.x * root.width : 0
        y: circle ? circle.y * root.width : 0
        width: circle ? circle.side * root.width : 0
        height: width
        radius: width / 2 // derived: a circle
        color: root.scene ? root.scene.hot : "transparent"
    }
    Repeater {
        id: pieces
        // Counted, not given the list: a letter typed moves the pieces that
        // are there instead of making every one again.
        model: root.tiles.length
        onItemAdded: Qt.callLater(root.settle)
        Loader {
            id: piece
            required property int index
            readonly property var tile: root.tiles[index] || null
            active: tile !== null
            sourceComponent: CoverTile {
                objectName: "coverTile"
                tile: piece.tile
                scene: root.scene
                side: root.width
                onSettledChanged: Qt.callLater(root.settle)
            }
        }
    }
    Loader {
        anchors.fill: parent
        active: root.scene !== null && root.scene.title !== null
        sourceComponent: CoverTitle { title: root.scene.title; scene: root.scene; side: root.width }
    }
}
