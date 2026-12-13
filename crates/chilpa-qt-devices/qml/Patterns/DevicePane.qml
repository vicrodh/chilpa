import QtQuick
import QtQuick.Controls.Basic as Controls
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"
import "../Theme"

// Device: what is on the player. The head names the player and its space by
// origin; under it, the player's music once Chilpa has read it, or why it
// cannot: the player is held, the storage is not connected or reading it
// failed. While it cannot, what this computer synced there is still listed,
// as Synced music did, and the storages connected now are offered.
Item {
    id: pane
    property var backend: null
    property var document: ({})
    property var status: ({})
    property var device: ({})
    property var music: ({})
    property bool busy: false
    property bool narrow: false
    property bool grid: true
    signal layoutAsked(bool grid)
    signal addAsked(string id)
    signal changesAsked()
    readonly property bool held: !!status.error?.release
    readonly property bool readable: document.can_review === true && !held
    readonly property var others: (document.destinations || []).filter(row => row.id !== "mounted" && row.id !== status.destination)
    readonly property bool failed: readable && !!device.error && device.loading !== true
    // Readable, but nothing read, nothing reading and nothing failed: another job runs, or the read is about to start.
    readonly property bool unread: readable && device.loaded !== true && device.loading !== true && !device.error
    readonly property bool listing: player.active || recorded.active
    // The status error this section shows itself, so the screen does not repeat it: a held
    // player, or a staging the removal bar says was refused.
    readonly property bool ownsError: held || (!!status.error && player.item !== null && player.item.stageFailed === true && player.item.unstaged > 0)
    // A read of the player in progress offers its own Cancel, under the head.
    readonly property bool offersCancel: readable && device.loading === true
    // The height kept for what sits under the head, which scrolls for the rest: the player's view
    // with its bar over the list.
    readonly property real listFloor: Math.max(DeviceLayout.galleryHeight, player.item ? player.item.naturalHeight : 0) + Metrics.gap16 // derived: the floor and the gap over it
    // A pane where the head would keep less than a row folds: the head, the player's bar and its count
    // scroll away with the list as one, and the list takes the pane down to its foot.
    readonly property bool folded: player.item !== null && pane.height - listFloor < DeviceLayout.rowHeight
    // Folded, what rides the list's margin over the player's bar: the head and the gap under it.
    readonly property real lead: folded ? head.implicitHeight + Metrics.gap16 : 0
    clip: folded

    Flickable {
        id: top
        objectName: "devicePaneHead"
        // Over the list, whose margin it rides while folded, a pixel for a pixel.
        z: 1
        y: pane.folded ? -player.item.scrolled : 0
        width: parent.width
        // The list under the head keeps a bounded table's height; a short window scrolls the head.
        // Folded, it is cut where the list's view ends, so it never draws over the foot.
        height: pane.folded ? Math.min(head.implicitHeight, Math.max(0, pane.height - player.item.footRoom - y)) : Math.min(head.implicitHeight, Math.max(0, pane.height - (pane.listing ? pane.listFloor : 0)))
        contentWidth: width
        contentHeight: head.implicitHeight
        clip: true
        interactive: !pane.folded && contentHeight > height
        boundsBehavior: Flickable.StopAtBounds
        // Folded, the head rides the list: a scrollbar of its own would move it off that ride.
        Controls.ScrollBar.vertical: ViewportScrollBar { objectName: "devicePaneHeadScrollBar"; gutter: Metrics.gap4; policy: pane.folded ? Controls.ScrollBar.AlwaysOff : Controls.ScrollBar.AsNeeded }
        Column {
            id: head
            width: top.width
            spacing: Metrics.gap16
            DeviceHero {
                objectName: "deviceHero"
                width: parent.width
                document: pane.document
                status: pane.status
                device: pane.device
                narrow: pane.narrow
                // Folded, at any width, the drawing and the facts give the bar and the count their room in the list's view.
                folded: pane.folded
                busy: pane.busy
                onPictureChosen: path => pane.backend.setDevicePicture(path)
                onGenericAsked: pane.backend.clearDevicePicture()
            }
            // A picture the profile could not take: the profile's own, so shown whether the player is read or not.
            DeviceNotice { objectName: "devicePictureError"; width: parent.width; visible: !!pane.document.device_picture_error; error: pane.document.device_picture_error || null; busy: pane.busy }
            DeviceNotice { objectName: "deviceHeldNotice"; width: parent.width; visible: pane.held; error: pane.held ? pane.status.error : null; busy: pane.busy; onReleaseAsked: pane.backend.releasePlayer() }
            Text { objectName: "deviceMissingNotice"; width: parent.width; visible: !pane.readable && !pane.held && text !== ""; text: pane.document.storage_notice || ""; textFormat: Text.PlainText; wrapMode: Text.WordWrap; font.pointSize: Type.body; color: Theme.color.textSecondary }
            DeviceConnectedNow {
                width: parent.width
                visible: !pane.readable && pane.others.length > 0
                rows: pane.others
                profiles: pane.document.profiles || []
                current: pane.status.profile || ""
                busy: pane.busy
                onProfileAsked: id => pane.backend.selectProfile(id)
                onDestinationAsked: id => pane.backend.selectDestination(id)
                // The form chooses it; the active storage changes only when it is saved.
                onAddAsked: id => pane.addAsked(id)
            }
            Flow {
                objectName: "deviceReading"
                visible: pane.readable && pane.device.loading === true
                width: parent.width
                spacing: Metrics.gap12
                Text { objectName: "deviceReadingLabel"; width: Math.min(implicitWidth, parent.width); height: Metrics.pillHeight; verticalAlignment: Text.AlignVCenter; text: pane.status.label || I18n.tr("Reading the player…", I18n.rev); textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.body; color: Theme.color.textSecondary }
                PillButton {
                    objectName: "deviceReadCancel"
                    text: I18n.tr("Cancel", I18n.rev)
                    enabled: pane.status.phase !== "cancelling"
                    Accessible.role: Accessible.Button
                    Accessible.name: text
                    Accessible.onPressAction: if (enabled) clicked()
                    onClicked: pane.backend.cancel()
                }
            }
            Flow {
                objectName: "deviceNotRead"
                visible: pane.unread
                width: parent.width
                spacing: Metrics.gap12
                Text { width: Math.min(implicitWidth, parent.width); height: Metrics.pillHeight; verticalAlignment: Text.AlignVCenter; text: I18n.tr("Chilpa has not read the player yet.", I18n.rev); textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.body; color: Theme.color.textSecondary }
                PillButton {
                    objectName: "deviceReadFirst"
                    text: I18n.tr("See what is on the player", I18n.rev)
                    maximumWidth: parent.width
                    enabled: !pane.busy
                    Accessible.role: Accessible.Button
                    Accessible.name: text
                    Accessible.onPressAction: if (enabled) clicked()
                    onClicked: pane.backend.readDevice()
                }
            }
            DeviceNotice { objectName: "deviceReadError"; width: parent.width; visible: pane.failed; error: pane.device.error || null; busy: pane.busy }
            PillButton {
                objectName: "deviceReadAgain"
                visible: pane.failed
                text: I18n.tr("Read the player again", I18n.rev)
                maximumWidth: parent.width
                enabled: !pane.busy
                Accessible.role: Accessible.Button
                Accessible.name: text
                Accessible.onPressAction: if (enabled) clicked()
                onClicked: pane.backend.readDevice()
            }
        }
        ListRider { list: pane.folded ? player.item.list : null; active: pane.folded }
    }
    Loader {
        id: player
        objectName: "devicePlayerLoader"
        y: pane.folded ? 0 : top.height + Metrics.gap16
        width: parent.width
        height: Math.max(0, pane.height - y)
        active: pane.readable && pane.device.loaded === true
        sourceComponent: Component {
            DevicePlayerView {
                objectName: "devicePlayerView"
                backend: pane.backend
                device: pane.device
                error: pane.status.error || null
                busy: pane.busy
                narrow: pane.narrow
                grid: pane.grid
                folded: pane.folded
                lead: pane.lead
                onLayoutAsked: grid => pane.layoutAsked(grid)
                onChangesAsked: pane.changesAsked()
            }
        }
    }
    Loader {
        id: recorded
        objectName: "deviceRecordedLoader"
        y: top.height + Metrics.gap16
        width: parent.width
        height: Math.max(0, pane.height - y)
        active: !pane.readable && pane.music.source === "recorded"
        sourceComponent: Component {
            Item {
                Text {
                    id: label
                    objectName: "deviceRecordedLabel"
                    width: Math.min(implicitWidth, parent.width)
                    text: I18n.tr("Synced from this computer", I18n.rev)
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    font.capitalization: Font.AllUppercase
                    font.pointSize: Type.label
                    font.weight: Type.semibold
                    font.letterSpacing: Type.labelTracking
                    color: Theme.color.textSecondary
                    Accessible.role: Accessible.Heading
                    Accessible.name: text
                }
                DeviceBrowser {
                    y: label.height + Metrics.gap8
                    width: parent.width
                    height: Math.max(0, parent.height - y)
                    document: pane.music
                    busy: pane.busy
                    onAlbumAsked: id => pane.backend.openBrowserAlbum(id)
                    onBackAsked: pane.backend.browserBack()
                    onFilterEdited: text => pane.backend.filterBrowser(text)
                    onViewAsked: view => pane.backend.browserView(view)
                    onPageAsked: at => pane.backend.browserPage(at)
                    onReloadAsked: pane.backend.reloadBrowser()
                }
            }
        }
    }
}
