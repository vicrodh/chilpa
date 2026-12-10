import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.pages
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// The column filters of one collection page: the selection kept for its
// plugin and view, the copy of the whole collection Chilpa filters, and the
// window the list reads. These are not the header's control filters, which
// travel to the plugin in the route.
Item {
    id: filtering

    // The route shown, and the route whose header is in (`opened`): until they agree no
    // filters are read and no copy opens, so a reused page never runs one view's filters on
    // another's route.
    required property string source
    property string opened: ""
    required property string plugin
    required property string base
    required property var collection
    required property var viewMode
    property bool active: false
    // The collection header says the plugin is refreshing it.
    property bool updating: false
    readonly property string route: opened === source && plugin !== "" ? source : ""
    readonly property bool ready: route !== ""

    readonly property alias columns: columnState
    readonly property alias copy: copyModel
    readonly property bool filtered: columnState.filtered
    // The list and the grid read the copy while filters narrow it; a view of cards only
    // (artists, labels) has no copy walked and no columns to filter.
    readonly property var window: filtered && viewMode.shape !== "grid" ? copyModel : collection
    // A filtered copy is empty only once it was read whole and nothing is waiting.
    readonly property bool copyEmpty: !copyModel.busy && copyModel.complete && !copyModel.updating && copyModel.count === 0 && copyModel.error === ""

    CollectionColumnState { id: columnState; plugin: filtering.ready ? filtering.plugin : ""; base: filtering.ready ? filtering.base : "" }
    CollectionCopyModel {
        id: copyModel
        objectName: "collectionCopyModel"
        route: filtering.route
        active: filtering.active
        filters: JSON.stringify(columnState.filters)
        filling: (filtering.viewMode.mode === "list" || columnState.filtered) && !filtering.updating && filtering.viewMode.shape !== "grid"
    }
    PulseClock { slow: true; minimumInterval: 100; running: filtering.active && copyModel.busy; onTriggered: copyModel.poll() }
}
