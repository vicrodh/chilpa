import QtQuick
import app.chilpa.cover.maker
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// Makes a cover out of the covers a playlist or a record has. Closed, none
// of it is alive: no drawing, no picture and no thread.
Modal {
    id: dialog
    objectName: "coverMaker"
    property string kind: "playlist"
    property real subjectId: 0
    signal kept()
    preferredWidth: CoverSizes.dialog
    heightRatio: 0.94

    function show(what, id) {
        kind = what
        subjectId = id
        open()
        CoverMaker.begin(what, id)
    }
    onClosed: CoverMaker.finish()

    Loader {
        width: parent.width
        active: dialog.visible
        sourceComponent: CoverStudio {
            objectName: "coverStudio"
            width: parent ? parent.width : 0
            tallest: dialog.maximumHeight - Metrics.modalInsets
            kind: dialog.kind
            subjectId: dialog.subjectId
            onCloseAsked: dialog.close()
            onKept: { dialog.kept(); dialog.close() }
        }
    }
}
