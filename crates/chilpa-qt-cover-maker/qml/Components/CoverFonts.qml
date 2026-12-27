pragma Singleton
import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// The faces a cover's title is set in. Read when the first cover is drawn,
// so a window that never makes one does not carry them.
QtObject {
    id: fonts
    readonly property FontLoader poster: FontLoader { source: "../../assets/fonts/anton.ttf" }
    readonly property FontLoader serif: FontLoader { source: "../../assets/fonts/dm-serif-display.ttf" }
    readonly property FontLoader wide: FontLoader { source: "../../assets/fonts/unbounded.ttf" }
    readonly property FontLoader marker: FontLoader { source: "../../assets/fonts/permanent-marker.ttf" }
    function family(font) {
        const face = fonts[font]
        return face && face.status === FontLoader.Ready ? face.font.family : Qt.application.font.family
    }
    function weight(font) { return font === "clean" || font === "wide" ? 800 : Type.regular }
}
