import QtQuick
import app.chilpa.kit
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// Asks before a collection is deleted. The kit's confirmation closes before
// what it confirmed is done; this one stays with what went wrong.
Modal {
    id: question
    objectName: "mixtapeDeletion"
    property int mixtapeId: 0
    property string name
    property string error

    function ask(id, name) {
        mixtapeId = id
        question.name = name
        error = ""
        open()
        accept.forceActiveFocus()
    }
    function answer() {
        const said = JSON.parse(Mixtapes.write(JSON.stringify({ do: "delete", id: mixtapeId })))
        if (said.error) { error = said.error; return }
        close()
    }

    Column {
        width: parent.width
        spacing: Metrics.gap12
        Text {
            width: parent.width
            text: I18n.tr("Delete collection?", I18n.rev)
            wrapMode: Text.WordWrap
            font.pointSize: Type.titleSmall
            font.weight: Type.bold
            color: Theme.color.textPrimary
        }
        Text {
            objectName: "mixtapeDeletionMessage"
            width: parent.width
            text: I18n.trArgs("“{}” will be deleted. Your music stays as it is.", [question.name], I18n.rev)
            textFormat: Text.PlainText
            wrapMode: Text.WrapAtWordBoundaryOrAnywhere
            font.pointSize: Type.body
            color: Theme.color.textSecondary
        }
        Text {
            objectName: "mixtapeDeletionError"
            visible: question.error !== ""
            width: parent.width
            text: question.error
            textFormat: Text.PlainText
            wrapMode: Text.WordWrap
            font.pointSize: Type.body
            color: Theme.color.statusNegative
        }
        Flow {
            width: parent.width
            spacing: Metrics.gap8
            layoutDirection: Qt.RightToLeft
            PillButton { id: accept; objectName: "mixtapeDelete"; text: I18n.tr("Delete", I18n.rev); onClicked: question.answer() }
            PillButton { text: I18n.tr("Cancel", I18n.rev); onClicked: question.close() }
        }
    }
}
