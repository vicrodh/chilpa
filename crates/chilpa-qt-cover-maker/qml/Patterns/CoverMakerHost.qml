import QtQuick
import app.chilpa.cover.maker
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The window's one cover dialog, built the first time anything asks for it.
Item {
    Deferred { id: place; objectName: "coverMakerPlace"; sourceComponent: CoverMakerModal {} }
    Connections {
        target: CoverMaker
        function onRequested(kind, id) { place.need().show(kind, id) }
    }
}
