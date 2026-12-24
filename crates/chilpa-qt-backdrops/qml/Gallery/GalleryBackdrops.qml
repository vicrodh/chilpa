import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"

// The picture behind a person's page, with the page's text over it.
Item {
    implicitWidth: Metrics.linkModal * 2 // derived: a page's proportions, small
    implicitHeight: Metrics.backdropHeight
    Backdrop { anchors.fill: parent; name: "Johann Sebastian Bach" }
    Text { x: Metrics.contentX; y: Metrics.contentTop; text: "Johann Sebastian Bach"; font.pointSize: Type.display; font.weight: Type.bold; color: Theme.color.textPrimary }
}
