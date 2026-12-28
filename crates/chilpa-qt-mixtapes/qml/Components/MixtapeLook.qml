import QtQuick
import app.chilpa

// How the listener left a collection's page: its view, its order and what it
// filters by, kept for each one until it is deleted (MixtapesHost).
QtObject {
    id: look
    property double mixtapeId: 0
    property string view: "list"
    property string order: "custom"
    property var kinds: []
    property var sources: []
    onMixtapeIdChanged: read()
    Component.onCompleted: read()

    function read() {
        let kept = {}
        try { kept = JSON.parse(SettingsModel.kept("ui.collections." + mixtapeId) || "{}") } catch (unreadable) {}
        view = ["list", "grid", "expanded"].includes(kept.view) ? kept.view : "list"
        order = kept.order || "custom"
        kinds = kept.kinds || []
        sources = kept.sources || []
    }
    function set(changes) {
        Object.assign(look, changes)
        SettingsModel.keep("ui.collections." + mixtapeId, JSON.stringify({ view: view, order: order, kinds: kinds, sources: sources }))
    }
}
