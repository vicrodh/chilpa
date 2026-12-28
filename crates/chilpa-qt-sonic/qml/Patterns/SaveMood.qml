import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The name of the playlist a mood is kept as.
Modal {
    id: question
    objectName: "saveMood"
    signal saved(string name)
    function ask(name) { field.text = name; open(); field.focusInput() }
    function answer() {
        const name = field.text.trim()
        if (name === "") return
        close()
        saved(name)
    }
    Column {
        width: parent.width
        spacing: Metrics.gap12
        Text { width: parent.width; text: I18n.tr("Save as playlist", I18n.rev); wrapMode: Text.WordWrap; font.pointSize: Type.titleSmall; font.weight: Type.bold; color: Theme.color.textPrimary }
        Text { width: parent.width; text: I18n.tr("It keeps the tracks that are here now.", I18n.rev); wrapMode: Text.WordWrap; font.pointSize: Type.body; color: Theme.color.textSecondary }
        TextField { id: field; objectName: "saveMoodName"; width: parent.width; placeholder: I18n.tr("Name", I18n.rev); onAccepted: question.answer() }
        Flow {
            id: actions
            width: parent.width
            layoutDirection: Qt.RightToLeft
            spacing: Metrics.gap8
            PillButton { objectName: "saveMoodAccept"; maximumWidth: actions.width; kind: "primary"; enabled: field.text.trim() !== ""; text: I18n.tr("Save", I18n.rev); onClicked: question.answer() }
            PillButton { maximumWidth: actions.width; text: I18n.tr("Cancel", I18n.rev); onClicked: question.close() }
        }
    }
}
