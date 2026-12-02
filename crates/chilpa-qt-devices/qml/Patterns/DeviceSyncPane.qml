import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"

// Sync: what goes to the player. The saved selections; one opens to its
// tracks; at the foot, how many are checked, whether unchecked music leaves
// too, and Review changes, with the reason when the storage is missing.
Item {
    id: pane
    property var backend: null
    property var document: ({})
    property var status: ({})
    property var music: ({})
    property bool busy: false
    signal reviewAsked()
    readonly property bool opened: !!music.source && music.source !== "recorded"
    // Review changes asks for a task: it waits for a storage, for the task that runs and for a recovery.
    readonly property bool reviewable: document.can_review === true && !busy && status.error?.recovery !== true

    DeviceSelection {
        visible: !pane.opened
        width: parent.width
        height: Math.max(0, foot.y - Metrics.gap12)
        rows: pane.document.options || []
        query: pane.document.filter || ""
        kind: pane.document.selection_kind || "all"
        page: pane.document.selection_page || 0
        pages: pane.document.selection_pages || 1
        busy: pane.busy
        onToggled: id => pane.backend.toggle(id)
        onOpened: id => pane.backend.browse(id)
        onKindAsked: kind => pane.backend.selectionKind(kind)
        onPageAsked: page => pane.backend.selectionPage(page)
        onFilterEdited: text => pane.backend.filter(text)
    }
    DeviceBrowser {
        visible: pane.opened
        width: parent.width
        height: Math.max(0, foot.y - Metrics.gap12)
        document: pane.opened ? pane.music : ({})
        busy: pane.busy
        onAlbumAsked: id => pane.backend.openBrowserAlbum(id)
        onBackAsked: pane.backend.browserBack()
        onFilterEdited: text => pane.backend.filterBrowser(text)
        onViewAsked: view => pane.backend.browserView(view)
        onPageAsked: at => pane.backend.browserPage(at)
        onReloadAsked: pane.backend.reloadBrowser()
    }
    Column {
        id: foot
        anchors.bottom: parent.bottom
        width: parent.width
        spacing: Metrics.gap8
        Rectangle { width: parent.width; height: Metrics.hairline; color: Theme.color.strokeHairline }
        Flow {
            width: parent.width
            spacing: Metrics.gap16
            Text { objectName: "deviceSelectedCount"; width: Math.min(implicitWidth, foot.width); height: Metrics.pillHeight; visible: text !== ""; verticalAlignment: Text.AlignVCenter; elide: Text.ElideRight; text: pane.document.selected || ""; textFormat: Text.PlainText; font.pointSize: Type.row; font.weight: Type.semibold; color: Theme.color.textPrimary }
            CircleCheck {
                id: pruning
                objectName: "deviceRemoveUnselected"
                width: Math.min(implicitWidth, foot.width)
                text: I18n.tr("Also remove music files no longer selected", I18n.rev)
                Accessible.name: text
                Accessible.description: I18n.tr("Unselected playlists are removed after approval. Enable this option to remove unselected music too.", I18n.rev)
                checked: pane.status.remove_unselected === true
                enabled: !pane.busy
                onClicked: pane.backend.removals(!pane.status.remove_unselected)
                HoverHandler { enabled: pruning.visible; onHoveredChanged: hovered ? TipState.show(pruning.Accessible.description, pruning) : TipState.hide(pruning) }
                Component.onDestruction: TipState.hide(pruning)
            }
            PillButton {
                objectName: "devicePreview"
                kind: "primary"
                text: I18n.tr("Review changes", I18n.rev)
                maximumWidth: foot.width
                enabled: pane.reviewable
                Accessible.role: Accessible.Button
                Accessible.name: text
                Accessible.description: pane.document.can_review === true ? "" : pane.document.storage_notice || ""
                Accessible.onPressAction: if (enabled) clicked()
                onClicked: { pane.backend.preview(false); pane.reviewAsked() }
            }
        }
        Text { objectName: "deviceSyncStorageNotice"; width: parent.width; visible: pane.document.can_review !== true && text !== ""; text: pane.document.storage_notice || ""; textFormat: Text.PlainText; wrapMode: Text.WordWrap; font.pointSize: Type.small; color: Theme.color.textSecondary }
    }
}
