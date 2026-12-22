import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../Components"

// The user's own accent, picked under the row of accents. The window shows
// the colour while it is dragged; `committed` says it once, when the drag
// ends or a HEX is typed, so nothing is written on every move.
Item {
    id: panel

    signal committed(string hex)

    function commit(hex) { if (/^#[0-9a-f]{6}$/i.test(hex)) panel.committed(hex) }

    implicitHeight: picker.implicitHeight

    ColorPicker {
        id: picker
        objectName: "accentPicker"
        width: panel.width
        value: Theme.color.accent
        onPicked: (hex) => ThemeModel.previewAccent(hex)
        onReleased: panel.commit(picker.currentHex)
        onHexCommitted: (hex) => panel.commit(hex)
    }
}
