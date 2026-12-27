import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The words on a cover, where they go and the face they are set in.
Column {
    id: root
    property var recipe: null
    signal changed(var change)
    readonly property var places: ["off", "top", "center", "bottom"]
    readonly property var faces: [
        { font: "poster", text: I18n.tr("Poster", I18n.rev) }, { font: "clean", text: I18n.tr("Plain", I18n.rev) },
        { font: "serif", text: I18n.tr("Serif", I18n.rev) }, { font: "wide", text: I18n.tr("Wide", I18n.rev) }, { font: "marker", text: I18n.tr("Marker", I18n.rev) }
    ]
    spacing: Metrics.gap8

    PickerLabel { text: I18n.tr("Title", I18n.rev) }
    Flow {
        width: parent.width
        spacing: Metrics.gap8
        TextField {
            id: words
            objectName: "coverTitleField"
            width: Math.max(Metrics.selectWidth, parent.width - where.width - parent.spacing)
            height: where.height
            onTextEdited: root.changed({ title: text })
            Binding on text { when: !words.editing; restoreMode: Binding.RestoreNone; value: root.recipe ? root.recipe.title : "" }
        }
        SegmentedControl {
            id: where
            objectName: "coverTitlePlace"
            options: [{ text: I18n.tr("Off", I18n.rev) }, { text: I18n.tr("Top", I18n.rev) }, { text: I18n.tr("Center", I18n.rev) }, { text: I18n.tr("Bottom", I18n.rev) }]
            current: root.recipe ? root.places.indexOf(root.recipe.place) : -1
            onActivated: index => root.changed({ place: root.places[index] })
        }
    }
    Row {
        width: parent.width
        spacing: Metrics.gap6
        Repeater {
            model: root.faces
            Pick {
                id: face
                objectName: "coverFace"
                required property var modelData
                width: Math.floor((root.width - Metrics.gap6 * (root.faces.length - 1)) / root.faces.length)
                height: Metrics.button32
                radius: Metrics.radiusControl
                chosen: root.recipe !== null && root.recipe.font === modelData.font
                Accessible.name: modelData.text
                onPicked: root.changed({ font: modelData.font })
                Text {
                    anchors.fill: parent
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                    fontSizeMode: Text.HorizontalFit
                    minimumPointSize: Type.micro
                    text: face.modelData.text
                    font.family: CoverFonts.family(face.modelData.font)
                    font.weight: CoverFonts.weight(face.modelData.font)
                    font.pointSize: Type.body
                    color: Theme.color.textPrimary
                }
            }
        }
    }
}
