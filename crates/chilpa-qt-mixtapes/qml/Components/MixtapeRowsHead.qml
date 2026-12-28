import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// The titles over a collection's rows, and how wide each column is. They
// order nothing: the order is chosen among the page's tools.
Item {
    id: head
    property MixtapeColumns columns: null
    implicitHeight: Metrics.rowHeader

    Title { anchors.right: first.left; anchors.rightMargin: Metrics.gap12 + Metrics.artRow + Metrics.gap12; text: "#" }
    Title { id: first; x: head.columns ? head.columns.lead : 0; width: head.columns ? head.columns.title : 0; text: I18n.tr("Item", I18n.rev) }
    Repeater {
        model: head.columns ? head.columns.shown : []
        Title {
            required property var modelData
            x: head.columns.places[modelData.name] ?? 0
            width: modelData.width
            horizontalAlignment: modelData.last ? Text.AlignRight : Text.AlignLeft
            text: modelData.text
        }
    }
    Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: Theme.color.strokeHairline }

    component Title: Text {
        anchors.verticalCenter: parent ? parent.verticalCenter : undefined
        elide: Text.ElideRight
        font.pointSize: Type.label
        font.weight: Type.medium
        color: Theme.color.textSecondary
    }
}
