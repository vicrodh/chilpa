import QtQuick

// Changes: review, approve, sync. Before a review, the removals chosen in
// Device and Review changes; then the review's stages; the ready list with
// its approvals; and the transfer, the last sync, a cancelled one or an
// interrupted one. `mode` says which. Each mode is mounted when it begins,
// so a review starts with no stages and a ready list with its approvals unset.
Item {
    id: pane
    property var backend: null
    property var document: ({})
    property var status: ({})
    property var device: ({})
    property var rows: []
    property int page: 0
    property bool busy: false
    property bool narrow: false
    signal deviceAsked()
    readonly property string phase: status.phase || "idle"
    // A task runs when the owner says so or the status does: Cancel shows and the other actions wait.
    readonly property bool working: busy || status.busy === true
    // A task that puts the status back as it was (a reconnect, a browse, a picture) runs over a
    // ready review without unmounting it, so its approvals stay. One binding over the status, so a
    // new status never passes through a mode it does not end in.
    readonly property string mode: {
        const phase = status.phase || "idle"
        if (phase === "review" || ((status.plan || "") !== "" && ["reconnecting", "browsing", "picture"].includes(phase))) return "ready"
        if (phase === "preparing" || phase === "downloading" || (phase === "cancelling" && !!status.review_stage)) return "reviewing"
        return ["transferring", "cancelling", "done", "ejecting", "cancelled", "error"].includes(phase) ? "progress" : "before"
    }
    // A review offers Cancel while it runs, and so does a transfer; the screen offers it for the rest.
    readonly property bool offersCancel: mode === "reviewing" || (mode === "progress" && working)

    Loader {
        objectName: "deviceChangesState"
        anchors.fill: parent
        sourceComponent: pane.mode === "ready" ? ready : pane.mode === "reviewing" ? reviewing : pane.mode === "progress" ? progress : before
    }
    Component { id: before; ChangesBefore { backend: pane.backend; document: pane.document; device: pane.device; busy: pane.working; narrow: pane.narrow } }
    Component { id: reviewing; ChangesReview { backend: pane.backend; status: pane.status } }
    Component { id: ready; ChangesReady { backend: pane.backend; document: pane.document; status: pane.status; device: pane.device; rows: pane.rows; page: pane.page; busy: pane.working; narrow: pane.narrow } }
    Component { id: progress; ChangesProgress { backend: pane.backend; document: pane.document; status: pane.status; device: pane.device; rows: pane.rows; page: pane.page; busy: pane.working; narrow: pane.narrow; onDeviceAsked: pane.deviceAsked() } }
}
