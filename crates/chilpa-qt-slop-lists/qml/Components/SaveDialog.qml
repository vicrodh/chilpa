import QtQuick
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// The playlist's name and description, asked before it is written. They
// start as the model's name for the list and the listener's request.
Modal {
    id: dialog
    objectName: "slopSaveDialog"
    property string folder: ""
    signal accepted(string title, string description)

    preferredWidth: Math.max(Metrics.modalInsets, Math.min(Metrics.playlistModalWidth, parent ? parent.width - Metrics.modalInset : Metrics.playlistModalWidth))

    function ask(title, description) {
        name.text = title
        about.text = description
        open()
        Qt.callLater(name.focusInput)
    }
    function save() {
        if (name.text.trim() === "") return
        dialog.accepted(name.text.trim(), about.text.trim())
        close()
    }

    Column {
        width: parent.width
        spacing: Metrics.gap12
        Row {
            width: parent.width
            Text {
                width: parent.width - closeButton.width
                text: I18n.tr("Create playlist", I18n.rev)
                font.pointSize: Type.titleSmall
                font.weight: Type.bold
                color: Theme.color.textPrimary
            }
            IconButton { id: closeButton; glyph: Icons.x; tip: I18n.tr("Close", I18n.rev); onClicked: dialog.close() }
        }
        Text { text: I18n.tr("Playlist name", I18n.rev); font.pointSize: Type.small; color: Theme.color.textSecondary }
        TextField {
            id: name
            objectName: "slopSaveName"
            width: parent.width
            placeholder: I18n.tr("Playlist name", I18n.rev)
            onAccepted: dialog.save()
        }
        Text { text: I18n.tr("Description", I18n.rev); font.pointSize: Type.small; color: Theme.color.textSecondary }
        MultilineField {
            id: about
            objectName: "slopSaveDescription"
            width: parent.width
            maximumLength: SlopTheme.promptLimit
            placeholder: I18n.tr("Description", I18n.rev)
        }
        Text {
            text: I18n.trArgs("in {}", [dialog.folder], I18n.rev)
            font.pointSize: Type.small
            color: Theme.color.textTertiary
        }
        Row {
            anchors.right: parent.right
            spacing: Metrics.gap8
            PillButton { text: I18n.tr("Cancel", I18n.rev); onClicked: dialog.close() }
            PillButton { objectName: "slopSaveConfirm"; kind: "primary"; glyph: Icons.plus; text: I18n.tr("Create playlist", I18n.rev); enabled: name.text.trim() !== ""; onClicked: dialog.save() }
        }
    }
}
