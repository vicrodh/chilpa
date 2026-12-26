import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../Theme"

// The palettes the covers lend: the ground, and on it the title's color and
// the one that stands out.
Flow {
    id: root
    property var palettes: []
    property var used: null
    signal picked(var palette)
    spacing: Metrics.gap8
    Repeater {
        model: root.palettes
        Pick {
            id: swatch
            objectName: "coverPalette"
            required property var modelData
            required property int index
            width: CoverSizes.swatchWide
            height: CoverSizes.swatchTall
            radius: Metrics.radiusControl
            framed: false
            chosen: root.used !== null && modelData.bg === root.used.bg && modelData.ink === root.used.ink && modelData.hot === root.used.hot
            Accessible.name: I18n.trArgs("Colors {}", [String(index + 1)], I18n.rev)
            color: modelData.bg
            border.width: chosen ? CoverSizes.ring : 1
            border.color: chosen ? Theme.color.textPrimary : Theme.color.strokeHairline
            onPicked: root.picked(modelData)
            Row {
                anchors.centerIn: parent
                spacing: Metrics.gap4
                Repeater {
                    model: [swatch.modelData.ink, swatch.modelData.hot]
                    Rectangle {
                        required property string modelData
                        width: CoverSizes.swatchDot
                        height: width
                        radius: width / 2 // derived: a circle
                        color: modelData
                    }
                }
            }
        }
    }
}
