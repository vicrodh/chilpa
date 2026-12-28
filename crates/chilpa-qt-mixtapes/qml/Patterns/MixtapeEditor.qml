import QtQuick
import app.chilpa.kit
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// A new collection's name, or the name and the description of one there is.
// What could not be saved is said here, and it stays open.
Modal {
    id: editor
    objectName: "mixtapeEditor"
    preferredWidth: Metrics.playlistModalWidth
    property int mixtapeId: 0
    property string error
    // It was deleted meanwhile, or could not be read: there is nothing to save.
    property bool gone: false
    readonly property bool valid: !gone && title.text.trim() !== ""
    signal made(int id)

    // Zero is a new one.
    function show(id) {
        const read = id > 0 ? JSON.parse(Mixtapes.catalog(Mixtapes.rev)) : ({})
        const kept = id > 0 ? (read.collections || []).find(mixtape => mixtape.id === id) : ({})
        mixtapeId = id
        gone = !kept
        title.text = kept?.name || ""
        about.text = kept?.description || ""
        error = read.error ? read.error : gone ? I18n.tr("That collection is gone.", I18n.rev) : ""
        open()
        title.focusInput()
    }
    function describe() { if (!gone) about.focusInput() }
    function save() {
        if (!valid) return
        const said = JSON.parse(Mixtapes.write(JSON.stringify(mixtapeId > 0
            ? { do: "edit", id: mixtapeId, name: title.text, description: about.text }
            : { do: "create", name: title.text })))
        if (said.error) { error = said.error; return }
        close()
        if (mixtapeId === 0) made(said.id)
    }

    Column {
        width: parent.width
        spacing: Metrics.gap8

        Text {
            objectName: "mixtapeEditorTitle"
            width: parent.width
            bottomPadding: Metrics.gap4
            text: editor.mixtapeId > 0 ? I18n.tr("Edit collection", I18n.rev) : I18n.tr("New collection", I18n.rev)
            wrapMode: Text.WordWrap
            font.pointSize: Type.titleSmall
            font.weight: Type.bold
            color: Theme.color.textPrimary
        }
        Text { text: I18n.tr("Name", I18n.rev); font.pointSize: Type.small; color: Theme.color.textSecondary }
        TextField {
            id: title
            objectName: "mixtapeName"
            width: parent.width
            placeholder: I18n.tr("Name", I18n.rev)
            onTextEdited: editor.error = ""
            onAccepted: editor.save()
        }
        Text { visible: about.visible; text: I18n.tr("Description", I18n.rev); font.pointSize: Type.small; color: Theme.color.textSecondary }
        TextField {
            id: about
            objectName: "mixtapeDescription"
            visible: editor.mixtapeId > 0
            width: parent.width
            placeholder: I18n.tr("Description", I18n.rev)
            onTextEdited: editor.error = ""
            onAccepted: editor.save()
        }
        Text {
            objectName: "mixtapeEditorError"
            visible: editor.error !== ""
            width: parent.width
            text: editor.error
            textFormat: Text.PlainText
            wrapMode: Text.WordWrap
            font.pointSize: Type.body
            color: Theme.color.statusNegative
        }
        Flow {
            width: parent.width
            topPadding: Metrics.gap8
            spacing: Metrics.gap8
            layoutDirection: Qt.RightToLeft
            PillButton {
                objectName: "mixtapeSave"
                kind: "primary"
                enabled: editor.valid
                text: editor.mixtapeId > 0 ? I18n.tr("Save", I18n.rev) : I18n.tr("Create", I18n.rev)
                onClicked: editor.save()
            }
            PillButton { text: I18n.tr("Cancel", I18n.rev); onClicked: editor.close() }
        }
    }
}
