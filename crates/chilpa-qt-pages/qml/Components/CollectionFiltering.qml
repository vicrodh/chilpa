import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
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
    readonly property bool narrowed: filtered && viewMode.shape !== "grid"
    // A first filter applied over the rows shown keeps them, where they are, until the copy
    // answers it, so a filter far down blanks nothing. Filters the page opens with are read from
    // the copy at once: the collection's own rows are not what the trail says.
    property bool holding: false
    readonly property bool readingCopy: narrowed && !holding
    readonly property var window: readingCopy ? copyModel : collection
    onNarrowedChanged: if (!narrowed) holding = false
    // The wait ends once the copy has answered the filters asked and nothing is pending.
    function release() { if (!copyModel.filtersPending && copyModel.filters === JSON.stringify(columnState.filters)) holding = false }
    // A filtered copy is empty only once it was read whole and nothing is waiting.
    readonly property bool copyEmpty: !copyModel.busy && copyModel.complete && !copyModel.updating && copyModel.count === 0 && copyModel.error === ""

    CollectionColumnState { id: columnState; plugin: filtering.ready ? filtering.plugin : ""; base: filtering.ready ? filtering.base : "" }
    CollectionCopyModel {
        id: copyModel
        objectName: "collectionCopyModel"
        route: filtering.route
        active: filtering.active
        filters: JSON.stringify(columnState.filters)
        // Walked only where it is read: a list with column names or a list play, or a filtered view.
        // A list of playlists has neither.
        filling: (filtering.viewMode.mode === "list" && filtering.viewMode.rowKind !== "playlist" || columnState.filtered)
            && !filtering.updating && filtering.viewMode.shape !== "grid"
    }
    Connections {
        target: columnState
        // Held only where the copy will answer: open on this route and shown.
        // A change the copy sends no select for has nothing to wait for: the copy says pending
        // in the same call it takes the filters, so it is read once the change is through.
        function onApplying() {
            filtering.holding = !filtering.readingCopy && filtering.ready && filtering.active
            if (filtering.holding) Qt.callLater(filtering.release)
        }
    }
    // New filters reach the page before the copy says they are pending: only the pending flag,
    // never their arrival, ends the wait.
    Connections { target: copyModel; function onFiltersPendingChanged() { filtering.release() } }
    // A favorite toggled or pages expired move the catalog: an idle copy polls once, finds the
    // collection's epoch moved and walks it again, keeping its rows until they are replaced.
    // The clock below polls the walk while it is busy.
    Connections {
        target: Sources
        function onRevisionChanged() {
            if (filtering.active && copyModel.filling) copyModel.poll()
        }
    }
    PulseClock { slow: true; minimumInterval: 100; running: filtering.active && copyModel.busy; onTriggered: copyModel.poll() }
}
