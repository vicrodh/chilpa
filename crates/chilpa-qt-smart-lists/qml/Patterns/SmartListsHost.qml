import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.playlists
import app.chilpa.smart.lists
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// The window's one editor of smart playlists and the questions their menus
// ask. The window makes one and each piece is loaded the first time it is
// asked for, so a listener without smart playlists pays for none.
Item {
    id: host
    function withEditor(then) { editor.active = true; then(editor.item) }

    Loader {
        id: editor
        objectName: "smartEditorLoader"
        active: false
        source: "SmartPlaylistEditor.qml"
        Connections { target: editor.item; function onSaved(id) { if (host.made) Navigation.go("smartPlaylist", id) } }
    }
    // The editor made a new list, which opens once it is kept.
    property bool made: false

    Loader {
        id: naming
        active: false
        sourceComponent: Modal {
            id: question
            objectName: "smartFreeze"
            property int listId: 0
            function ask(id, name) { listId = id; field.text = name; open(); field.focusInput() }
            function answer() { if (field.text.trim() === "") return; SmartLists.freeze(listId, field.text.trim()); close() }
            Column {
                width: parent.width
                spacing: Metrics.gap12
                Text { width: parent.width; text: I18n.tr("Save as static playlist", I18n.rev); wrapMode: Text.WordWrap; font.pointSize: Type.titleSmall; font.weight: Type.bold; color: Theme.color.textPrimary }
                Text { width: parent.width; text: I18n.tr("It keeps the tracks the rules choose now, and the rules do not change it again.", I18n.rev); wrapMode: Text.WordWrap; font.pointSize: Type.body; color: Theme.color.textSecondary }
                TextField { id: field; objectName: "smartFreezeName"; width: parent.width; placeholder: I18n.tr("Name", I18n.rev); onAccepted: question.answer() }
                Row {
                    anchors.right: parent.right
                    spacing: Metrics.gap8
                    PillButton { kind: "ghost"; text: I18n.tr("Cancel", I18n.rev); onClicked: question.close() }
                    PillButton { objectName: "smartFreezeSave"; kind: "primary"; enabled: field.text.trim() !== ""; text: I18n.tr("Save", I18n.rev); onClicked: question.answer() }
                }
            }
        }
    }
    Loader {
        id: deletion
        active: false
        sourceComponent: ConfirmationDialog {
            objectName: "smartDeletion"
            property int listId: 0
            title: I18n.tr("Delete smart playlist?", I18n.rev)
            confirmText: I18n.tr("Delete", I18n.rev)
            destructive: true
            onConfirmed: SmartLists.remove(listId)
        }
    }
    Loader {
        id: notice
        active: false
        sourceComponent: Modal {
            objectName: "smartNotice"
            property string reason
            Column {
                width: parent.width
                spacing: Metrics.gap12
                Text { objectName: "smartNoticeText"; width: parent.width; text: reason; textFormat: Text.PlainText; wrapMode: Text.WordWrap; font.pointSize: Type.body; color: Theme.color.textPrimary }
                PillButton { anchors.right: parent.right; kind: "primary"; text: I18n.tr("Close", I18n.rev); onClicked: notice.item.close() }
            }
        }
    }
    function say(reason) { notice.active = true; notice.item.reason = reason; notice.item.open() }

    // Collections has a host of its own; off, nothing of it is loaded.
    Loader { objectName: "mixtapesHostLoader"; active: Prefs.collectionsOn; source: "qrc:/qt/qml/app/chilpa/mixtapes/qml/Patterns/MixtapesHost.qml" }

    Connections {
        target: SmartLists
        function onEditAsked(id, rules) { host.made = id === 0; host.withEditor(item => item.show(id, rules)) }
        function onFreezeAsked(id, name) { naming.active = true; naming.item.ask(id, name) }
        function onDeleteAsked(id, name) {
            deletion.active = true
            deletion.item.listId = id
            deletion.item.message = I18n.trArgs("“{}” and its rules go. Your music stays as it is.", [name], I18n.rev)
            deletion.item.open()
        }
        function onRefused(reason) { host.say(reason) }
        function onFrozen(result) {
            const done = JSON.parse(result)
            if (done.error) return host.say(done.error)
            Playlists.refresh()
            Navigation.go("playlist", done.id)
        }
        // The window tells how every list's export went.
        function onExported(result) { PlaylistManager.exported(result) }
        function onRevChanged() { Navigation.refreshLabels() }
        function onRemoved(id) { Navigation.leftBehind("smartPlaylist", id) }
    }
}
