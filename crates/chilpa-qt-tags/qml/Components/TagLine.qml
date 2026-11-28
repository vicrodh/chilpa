import QtQuick
import app.chilpa.kit
import app.chilpa
import app.chilpa.tags
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// A record's tags under its header, and the way to add one. A record's tag
// counts for every track on it.
Flow {
    id: line
    property double albumId: 0
    readonly property string ids: JSON.stringify([albumId])
    readonly property var doc: albumId !== 0 ? JSON.parse(Tags.editor("album", ids, Tags.rev + I18n.rev) || "{}") : ({})

    visible: albumId !== 0
    spacing: Metrics.gap6

    Repeater {
        model: line.doc.tags || []
        delegate: TagChip {
            required property var modelData
            label: modelData.label
            group: modelData.group
            removable: false
        }
    }
    PillButton {
        objectName: "albumTag"
        kind: "ghost"
        glyph: Icons.tag
        text: I18n.tr("Add tag", I18n.rev)
        onClicked: Tags.edit("album", line.ids, true)
    }
}
