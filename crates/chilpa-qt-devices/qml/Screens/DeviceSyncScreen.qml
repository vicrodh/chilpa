import QtQuick
import QtQuick.Controls.Basic as Controls
import app.chilpa.devices
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"
import "../Patterns"
import "../Theme"

// Device sync: Device says what is on the player, Sync what goes to it, and
// Changes reviews, approves and syncs. Device reads the player by itself once
// it is shown with the profile's storage connected; nothing reads or polls
// while the screen is hidden. Each section shows its own errors; every other
// error shows under the header.
Item {
    id: screen
    property var backend: DeviceSync
    // Parsed in the binding, so a call that publishes is read back before it returns.
    readonly property var status: JSON.parse(backend.snapshot || "{}")
    readonly property var document: JSON.parse(backend.catalog || "{}")
    readonly property var music: JSON.parse(backend.browser || "{}")
    readonly property var device: JSON.parse(backend.device || "{}")
    property string section: "device"
    property bool creating: false
    // The storage the form starts with chosen, and the profile and storage it opened on.
    property string pairingChoice: ""
    property string pairingFrom: ""
    property string pairingProfile: ""
    onCreatingChanged: {
        if (!creating) { pairingChoice = ""; return }
        pairingFrom = status.destination || ""
        pairingProfile = status.profile || ""
        if (pairingChoice === "") pairingChoice = pairingFrom
    }
    property bool deviceGrid: true
    property bool syncGrid: true
    property string lastPhase: ""
    // The phase a cancel interrupted: "cancelling" ends the task it stopped, not a task of its own.
    property string interrupted: ""
    readonly property var sections: ["device", "sync", "changes"]
    // No profile counts only once the profiles were read: before that, an empty catalog is not a first run.
    readonly property bool setup: creating || (document.loaded === true && !document.has_profiles && !status.busy)
    // A first run holds its form once it shows: Save, Refresh, Release and a storage plugged in run
    // under it, and what was typed stays. Saving the first profile lets it go (show()).
    function holdFirstRun() { if (setup && document.has_profiles !== true) creating = true }
    onSetupChanged: Qt.callLater(holdFirstRun)
    readonly property bool compactSections: width < Metrics.deviceSelectWidth * 2 // derived: the space of two storage selectors
    // A narrow window: smaller drawing, facts on one line, the origin filter in a menu, searches on their own line.
    readonly property bool narrow: width < DeviceLayout.narrowWidth
    readonly property bool shown: visible && (!Window.window || (Window.window.visible && Window.window.visibility !== Window.Minimized))
    readonly property bool readable: document.can_review === true && !status.error?.release
    // The removals that wait in Changes, as a whole number whatever the facade sends.
    readonly property int staged: Math.max(0, Math.floor(Number(device.staged_count) || 0))
    // The status error the section in view already shows: a held player or a refused staging in
    // Device, an interrupted or cancelled sync in Changes. The pairing form shows none of them.
    readonly property bool ownsError: !setup && ((section === "device" && (!!status.error?.release || body.item?.ownsError === true))
        || (section === "changes" && ["error", "cancelled"].includes(status.phase)))
    // A task runs and nothing in view offers to cancel it: the row under the sections does.
    readonly property bool taskRow: backend.busy && body.item?.offersCancel !== true
    readonly property bool wantsRead: shown && !setup && section === "device" && readable && !backend.busy && device.loaded === false && device.loading !== true && !device.error && !status.error
    readonly property bool wantsRecorded: shown && !setup && section === "device" && !readable && (status.profile || "") !== "" && !backend.busy && music.source !== "recorded"
    readonly property real bottomEdge: height - Metrics.playerSpace - Metrics.gap20
    readonly property int minimumBodyHeight: Metrics.deviceTableHeader + Metrics.deviceRowHeight + Metrics.button32 + Metrics.gap24

    // A review, a sync or a recovery opens Changes when it begins or ends here. Phases that put
    // the status back as it was (a read, a browse, a reconnect, reloading the view on the way in)
    // leave the section alone: Device comes first. A recovery the reload brings back still goes
    // where it is recovered.
    function settle() {
        const phase = status.phase || ""
        if (phase === lastPhase) return
        const previous = lastPhase === "cancelling" ? interrupted : lastPhase
        if (phase === "cancelling") interrupted = lastPhase
        lastPhase = phase
        if (previous === "loading" && status.error?.recovery === true) { show("changes"); return }
        if (["browsing", "reconnecting", "reading", "picture", "releasing", "loading", "ejecting"].includes(previous)) return
        if (["review", "transferring", "done"].includes(phase) || status.error?.recovery === true) show("changes")
    }
    function openPairing(id) {
        pairingChoice = id || ""
        creating = true
    }
    // Save: only now the storage chosen in the form becomes the active one, and it is paired once it did.
    function pair(id, name, folder) {
        if ((status.destination || "") !== id) backend.selectDestination(id)
        if ((status.destination || "") === id) backend.createProfile(name, folder)
    }
    // The form changes the active storage only on Save. Back after a Save that failed puts the
    // profile it opened for back on its storage, while it is still connected; after a profile
    // chosen in the header, that profile keeps its own.
    function leavePairing() {
        const back = pairingFrom
        if (back !== "" && (status.profile || "") === pairingProfile && back !== (status.destination || "")
                && (document.destinations || []).some(row => row.id === back && row.writable !== false))
            backend.selectDestination(back)
        creating = false
    }
    // Another profile chosen in the header closes the form first, as Back would: a storage looked at
    // or tried there never stays under the new profile, which takes its own.
    function chooseProfile(id) {
        if (creating && id !== (status.profile || "")) leavePairing()
        backend.selectProfile(id)
    }
    function show(next) {
        const source = music.source || ""
        if ((source === "recorded" && next !== "device") || (source !== "" && source !== "recorded" && next !== "sync")) backend.closeBrowser()
        creating = false
        section = next
    }
    onWantsReadChanged: if (wantsRead) Qt.callLater(() => { if (screen.wantsRead) screen.backend.readDevice() })
    onWantsRecordedChanged: if (wantsRecorded) Qt.callLater(() => { if (screen.wantsRecorded) screen.backend.browse("recorded") })
    Component.onCompleted: { backend.enter(); settle(); holdFirstRun() }
    Component.onDestruction: backend.leave()
    onStatusChanged: settle()
    Connections {
        target: screen.backend
        function onProfileCreated() { screen.show("device") }
        function onSelectionStaged() { screen.show("sync") }
    }
    StorageEvents { objectName: "deviceStorageEvents"; active: screen.shown; onChanged: screen.backend.connectionsChanged() }
    Timer { objectName: "deviceProgressPoll"; interval: Motion.poll; repeat: true; running: screen.shown && screen.backend.busy; onTriggered: screen.backend.poll() }

    Flickable {
        id: headerViewport
        objectName: "deviceHeaderViewport"
        x: Metrics.contentX; y: Metrics.contentTop
        width: parent.width - Metrics.contentHorizontalMargins
        // A usable body stays under the header; long notices scroll within the rest.
        height: Math.min(head.height, Math.max(0, screen.bottomEdge - y - Metrics.gap24 - screen.minimumBodyHeight))
        contentWidth: width
        contentHeight: head.height
        clip: true
        interactive: contentHeight > height
        flickableDirection: Flickable.VerticalFlick
        boundsBehavior: Flickable.StopAtBounds
        Controls.ScrollBar.vertical: ViewportScrollBar { gutter: Metrics.gap4 }
        Column {
            id: head
            width: headerViewport.width
            spacing: Metrics.gap12
            DeviceHeader {
                width: parent.width
                document: screen.document
                status: screen.status
                busy: screen.backend.busy
                onProfileAsked: id => screen.chooseProfile(id)
                onRefreshAsked: screen.backend.refresh()
                onCreateAsked: screen.openPairing("")
                onProfilesAsked: profiles.open()
            }
            // Text or icons (the kit draws one of the two); the switch never waits for a task.
            SegmentedControl {
                id: tabs
                objectName: "deviceSections"
                visible: !screen.setup && screen.document.has_profiles === true
                readonly property var names: [I18n.tr("Device", I18n.rev), I18n.tr("Sync", I18n.rev), screen.status.phase === "done" ? I18n.tr("Last sync", I18n.rev) : I18n.tr("Changes", I18n.rev)]
                // The removals that wait: beside the word or the icon, so a touch screen reads them too.
                readonly property string waiting: screen.staged > 0 ? [names[2], String(screen.staged)].join(" · ") : ""
                options: [{ text: screen.compactSections ? "" : names[0], glyph: Icons.deviceMobile, tip: names[0] },
                    { text: screen.compactSections ? "" : names[1], glyph: Icons.music, tip: names[1] },
                    { text: screen.compactSections ? "" : names[2], glyph: Icons.list, count: screen.staged, tip: waiting || names[2] }]
                current: screen.sections.indexOf(screen.section)
                Accessible.role: Accessible.PageTabList
                Accessible.name: options[current] ? options[current].tip : ""
                Accessible.description: current === 2 ? "" : waiting
                onActivated: index => screen.show(screen.sections[index])
            }
            Flow {
                id: task
                objectName: "deviceTaskRow"
                visible: screen.taskRow
                width: parent.width
                spacing: Metrics.gap12
                Accessible.role: Accessible.StatusBar
                Accessible.name: taskLabel.text
                Text { id: taskLabel; objectName: "deviceTaskLabel"; width: Math.min(implicitWidth, task.width); height: Metrics.pillHeight; verticalAlignment: Text.AlignVCenter; elide: Text.ElideRight; text: screen.status.label || ""; textFormat: Text.PlainText; font.pointSize: Type.body; color: Theme.color.textSecondary }
                PillButton {
                    objectName: "deviceTaskCancel"
                    text: I18n.tr("Cancel", I18n.rev)
                    maximumWidth: task.width
                    enabled: screen.status.phase !== "cancelling"
                    Accessible.role: Accessible.Button
                    Accessible.name: text
                    Accessible.onPressAction: if (enabled) clicked()
                    onClicked: screen.backend.cancel()
                }
            }
            DeviceNotice { objectName: "deviceHeaderNotice"; width: parent.width; visible: !!screen.status.error && !screen.ownsError; error: screen.status.error || null; busy: screen.backend.busy; onReleaseAsked: screen.backend.releasePlayer() }
        }
    }
    Loader {
        id: body
        objectName: "deviceBody"
        x: Metrics.contentX
        y: headerViewport.y + headerViewport.height + Metrics.gap12
        width: parent.width - Metrics.contentHorizontalMargins
        height: Math.max(0, screen.bottomEdge - y)
        sourceComponent: screen.setup ? pairing : screen.section === "sync" ? syncPane : screen.section === "changes" ? changesPane : devicePane
    }
    DeviceProfiles { id: profiles; rows: screen.document.profiles || []; busy: screen.backend.busy; onForgetAsked: id => screen.backend.forgetProfile(id) }
    Component { id: pairing; DevicePairing { objectName: "devicePairing"; document: screen.document; busy: screen.backend.busy; narrow: screen.narrow; choice: screen.pairingChoice; onCreateAsked: (id, name, folder) => screen.pair(id, name, folder); onDismissed: screen.leavePairing() } }
    Component { id: devicePane; DevicePane { objectName: "devicePane"; backend: screen.backend; document: screen.document; status: screen.status; device: screen.device; music: screen.music; busy: screen.backend.busy; narrow: screen.narrow; grid: screen.deviceGrid; onLayoutAsked: grid => screen.deviceGrid = grid; onAddAsked: id => screen.openPairing(id); onChangesAsked: screen.show("changes") } }
    Component { id: syncPane; DeviceSyncPane { backend: screen.backend; document: screen.document; status: screen.status; music: screen.music; busy: screen.backend.busy; narrow: screen.narrow; grid: screen.syncGrid; onLayoutAsked: grid => screen.syncGrid = grid; onReviewAsked: screen.show("changes") } }
    Component { id: changesPane; DeviceChangesPane { backend: screen.backend; document: screen.document; status: screen.status; device: screen.device; rows: JSON.parse(screen.backend.pageRows || "[]"); page: screen.backend.page; busy: screen.backend.busy; narrow: screen.narrow; onDeviceAsked: screen.show("device") } }
}
