import QtQuick
import app.chilpa.kit
import app.chilpa.details
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// Opens the details beside the page of a record, whole, and closes them.
IconButton {
    property bool contrasted: false
    objectName: "albumDetails"
    round: true
    tone: contrasted ? "overlay" : "secondary"
    glyph: Lucide.bookHeadphones
    iconFamily: Lucide.font
    checked: Details.open
    tip: I18n.tr("Details", I18n.rev)
    onClicked: Details.open ? Details.open = false : Details.show()
}
