import QtQuick
import "../Theme"

// Draws a cover at the size of its file, out of sight, and writes it there.
Item {
    id: root
    signal drawn(string path)
    signal failed()
    readonly property bool busy: path !== ""
    property string path: ""
    property var scene: null
    width: 0
    height: 0
    clip: true

    function draw(what, where) {
        if (busy) return
        path = where
        scene = what
    }
    function done(ok) {
        const where = path
        path = ""
        scene = null
        if (ok) root.drawn(where)
        else root.failed()
    }
    Loader {
        id: sheet
        active: root.busy && root.scene !== null
        sourceComponent: CoverDrawing {
            width: CoverSizes.file
            height: CoverSizes.file
            scene: root.scene
            // Once: a piece settling again must not write the file twice.
            property bool taken: false
            onReadyChanged: {
                if (!ready || taken) return
                taken = grabToImage(result => root.done(result.saveToFile(root.path)), Qt.size(width, height))
                if (!taken) Qt.callLater(root.done, false)
            }
        }
    }
}
