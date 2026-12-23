import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// The player beside the rows, sliding as the sidebars do: it keeps its width
// inside a strip that opens and closes, and the rows take what is left.
Item {
    id: strip
    objectName: "queuePanelStrip"
    readonly property alias panel: now
    property alias lyrics: now.lyrics
    property alias visualizerFeed: now.visualizerFeed
    property alias scopeRenderer: now.scopeRenderer
    property alias visualizationsReady: now.visualizationsReady
    // Whether the screen is wide enough for it.
    property bool roomy: true
    readonly property bool wanted: roomy && now.open
    // How much of the panel shows, from none to all of it.
    property real out: wanted ? 1 : 0
    // Only the listener's click slides it; a window made narrower does not.
    Behavior on out {
        enabled: now.folding
        NumberAnimation { id: slide; duration: Motion.networkSlide; easing.type: Easing.InOutQuad; onRunningChanged: if (!running) now.folding = false }
    }
    width: Metrics.listenArt * out
    visible: wanted || out > 0
    clip: slide.running
    ListenNow {
        id: now
        x: strip.width - width
        width: Metrics.listenArt
        height: strip.height
        built: strip.wanted || strip.out > 0
    }
}
