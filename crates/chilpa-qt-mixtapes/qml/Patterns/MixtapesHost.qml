import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"

// The questions the menus of collections ask, and where what they do leads.
// The window makes one, while Collections is on, and each piece is loaded the
// first time it is asked for.
Item {
    id: host
    property QtObject coverMaker: MixtapeCoverMaker {}

    // A cover made there writes nothing here, and is on the list and the page.
    Connections { target: host.coverMaker; function onRevChanged() { Mixtapes.renew() } }

    Loader {
        id: editor
        objectName: "mixtapeEditorLoader"
        active: false
        source: "MixtapeEditor.qml"
        Connections { target: editor.item; function onMade(id) { Navigation.go("collection", id) } }
    }
    Loader {
        id: deletion
        objectName: "mixtapeDeletionLoader"
        active: false
        source: "MixtapeDeletion.qml"
    }
    Loader {
        id: picker
        objectName: "mixtapePickerLoader"
        active: false
        source: "MixtapePicker.qml"
    }
    Loader {
        id: outcome
        objectName: "mixtapeExportLoader"
        active: false
        source: "MixtapeExport.qml"
    }
    Loader {
        id: notice
        active: false
        sourceComponent: Modal {
            objectName: "mixtapeNotice"
            property string reason
            Column {
                width: parent.width
                spacing: Metrics.gap12
                Text { objectName: "mixtapeNoticeText"; width: parent.width; text: reason; textFormat: Text.PlainText; wrapMode: Text.WordWrap; font.pointSize: Type.body; color: Theme.color.textPrimary }
                PillButton { anchors.right: parent.right; kind: "primary"; text: I18n.tr("Close", I18n.rev); onClicked: notice.item.close() }
            }
        }
    }

    Connections {
        target: Mixtapes
        function onEditAsked(id) { editor.active = true; editor.item.show(id) }
        function onDescribeAsked(id) { editor.active = true; editor.item.show(id); editor.item.describe() }
        function onDeleteAsked(id, name) { deletion.active = true; deletion.item.ask(id, name) }
        function onAsking(request) { picker.active = true; picker.item.wait(request) }
        function onAsked(request, items, shown) { if (picker.item) picker.item.show(request, items, shown) }
        function onExportingChanged() { if (Mixtapes.exporting) { outcome.active = true; outcome.item.begin() } }
        function onExported(result) { if (outcome.item) outcome.item.result = JSON.parse(result) }
        function onRefused(reason) { notice.active = true; notice.item.reason = reason; notice.item.open() }
        function onItemOpened(screen, id, key) { if (key !== "") Navigation.goKey(screen, key); else Navigation.go(screen, id) }
        // Its name is on a tab, and a page of one that is gone goes too.
        function onRevChanged() { Navigation.refreshLabels() }
        function onRemoved(id) {
            Navigation.leftBehind("collection", id)
            // Another could have its id one day, and would open as it was left.
            const look = "ui.collections." + id
            if (SettingsModel.kept(look)) SettingsModel.keep(look, "")
        }
    }
}
