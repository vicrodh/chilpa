import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// A section's name in a side panel, as the queue's "Up next".
Text {
    height: visible ? Metrics.queueSection : 0
    leftPadding: Metrics.gap12
    verticalAlignment: Text.AlignVCenter
    font.pointSize: Type.label
    color: Theme.color.textTertiary
}
