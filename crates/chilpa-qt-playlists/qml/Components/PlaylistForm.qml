import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// Shared by creation and editing. Labels remain visible while typing.
Column {
    id: form
    property bool localMetadata: true
    // A server that takes no description from Chilpa leaves it out.
    property bool described: true
    property alias name: nameField.text
    property alias description: descriptionField.text
    property alias tags: tagsField.text
    // The image picked for a playlist that is not made yet.
    property string artwork
    // One that is there already: its cover changes at once, not with the rest.
    property int coverId: 0
    signal coverAsked()
    // Local folders organize the sidebar, so any playlist can sit in one.
    // The host says whether its playlist can, and hands the folders over.
    property bool offersFolder: true
    property var folders: []
    property int folderId: 0
    readonly property bool valid: name.trim() !== ""
    // The system's dialog answers whoever asked: this form, by its identity.
    readonly property string asker: "playlistForm " + String(form)
    signal accepted()
    spacing: Metrics.gap8

    function focusInput() { nameField.focusInput() }
    function reset() { name = ""; description = ""; tags = ""; artwork = ""; folderId = 0 }
    function loadFolders() { folders = JSON.parse(Playlists.catalogJson("") || "{}").folders || [] }

    Text { text: I18n.tr("Playlist name", I18n.rev); font.pointSize: Type.small; color: Theme.color.textSecondary }
    TextField {
        id: nameField
        objectName: "playlistName"
        width: parent.width
        placeholder: I18n.tr("Playlist name", I18n.rev)
        onAccepted: if (form.valid) form.accepted()
    }
    PlaylistNameNote { width: parent.width; name: nameField.text }
    Text { visible: form.described; text: I18n.tr("Description", I18n.rev); font.pointSize: Type.small; color: Theme.color.textSecondary }
    TextField { id: descriptionField; visible: form.described; width: parent.width; placeholder: I18n.tr("Description", I18n.rev) }
    Text { visible: form.localMetadata; text: I18n.tr("Tags, separated by commas", I18n.rev); font.pointSize: Type.small; color: Theme.color.textSecondary }
    TextField { id: tagsField; visible: form.localMetadata; width: parent.width; placeholder: I18n.tr("Tags, separated by commas", I18n.rev) }
    Text { visible: cover.visible; text: I18n.tr("Cover", I18n.rev); font.pointSize: Type.small; color: Theme.color.textSecondary }
    CoverField {
        id: cover
        visible: form.localMetadata || form.coverId !== 0
        width: parent.width
        playlistId: form.coverId
        picked: form.artwork
        onMakeAsked: form.coverAsked()
        onChooseAsked: SystemDialogs.pickFile(form.asker, I18n.tr("Choose a cover", I18n.rev),
            JSON.stringify([{name: I18n.tr("Images", I18n.rev), extensions: ["png", "jpg", "jpeg", "webp"]}]))
        onForgotten: form.artwork = ""
    }
    Text { visible: form.offersFolder && form.folders.length > 0; text: I18n.tr("Folder", I18n.rev); font.pointSize: Type.small; color: Theme.color.textSecondary }
    SelectField {
        objectName: "playlistFolder"
        visible: form.offersFolder && form.folders.length > 0
        width: Math.min(parent.width, Metrics.selectWidth)
        options: [I18n.tr("No folder", I18n.rev)].concat(form.folders.map(folder => folder.name))
        values: ["0"].concat(form.folders.map(folder => String(folder.id)))
        value: String(form.folderId)
        onPicked: chosen => form.folderId = Number(chosen)
    }
    Connections {
        target: SystemDialogs
        function onChosen(asker, path) { if (asker === form.asker) form.artwork = path }
    }
}
