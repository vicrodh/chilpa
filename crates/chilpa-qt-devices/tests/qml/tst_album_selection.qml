import QtQuick
import QtTest
import app.chilpa
import app.chilpa.devices
import app.chilpa.kit
import app.chilpa.mixtapes
import "../../../chilpa-qt-sources/qml/Patterns"

TestCase {
    name: "AlbumSelectionDevice"
    when: windowShown
    visible: true
    width: 960
    height: 600
    SelectionBar { id: bar; anchors.centerIn: parent }
    function cleanup() { AlbumActions.clearSelection(); Prefs.collectionsOn = false }
    function test_local_mixed_and_external_selection_data() {
        return [
            {tag: "local", ids: [7,9], enabled: true},
            {tag: "mixed", ids: [7,-9], enabled: true},
            {tag: "external", ids: [-7,-9], enabled: false}
        ]
    }
    function test_local_mixed_and_external_selection(data) {
        Navigation.page = "albums"
        DeviceSync.lastAction = []
        AlbumActions.selectedIds = data.ids
        AlbumActions.selectedCount = data.ids.length
        ++AlbumActions.rev
        AlbumActions.menuTrackIdsJson = "[81,82,91,92]"
        const button = findChild(bar, "albumSelectionDevice")
        verify(button !== null)
        compare(button.enabled, data.enabled)
        mouseClick(button, button.width / 2, button.height / 2)
        compare(Navigation.page, data.enabled ? "deviceSync" : "albums")
        compare(DeviceSync.lastAction, data.enabled ? ["tracks","[81,82,91,92]"] : [])
    }

    function test_selected_albums_go_in_as_albums() {
        AlbumActions.selectedIds = [7,-9]
        AlbumActions.selectedCount = 2
        const button = findChild(bar, "albumSelectionCollect"), narrow = bar.implicitWidth
        verify(!button.visible)
        Mixtapes.reset()
        Prefs.collectionsOn = true
        tryVerify(() => button.visible && bar.implicitWidth > narrow)
        compare(button.tip, "Add to collection…")
        mouseClick(button, button.width / 2, button.height / 2)
        compare(Mixtapes.noted, ["ask:album:[7,-9]"])
        Prefs.collectionsOn = false
        tryCompare(bar, "implicitWidth", narrow, 1000, "it leaves no gap")
    }
}
