import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"
import "../Theme"

// The head of Device: the drawing or the person's picture, the player's name,
// the profile, its storage and folder and how Chilpa reaches it, and the
// space by origin once Chilpa has read the storage; after a review, what the
// sync adds and the space it leaves. A narrow window keeps the drawing
// smaller and the facts on one line; so does a folded pane at any width,
// with the drawing smaller still. The picture changes only while no task
// runs.
Item {
    id: hero
    property var document: ({})
    property var status: ({})
    property var device: ({})
    property bool narrow: false
    property bool folded: false
    readonly property bool compact: narrow || folded
    property bool busy: false
    signal pictureChosen(string path)
    signal genericAsked()
    readonly property var profile: (document.profiles || []).find(row => row.id === status.profile) || ({})
    readonly property var destination: (document.destinations || []).find(row => row.id === status.destination) || null
    readonly property bool held: !!status.error?.release
    readonly property bool connected: document.can_review === true && !held
    readonly property bool reviewed: (status.plan || "") !== ""
    readonly property bool mountedFolder: status.destination === "mounted"
    // Never blank and never a board id: the player's name, else the profile's,
    // else the plain word.
    readonly property string name: (connected && destination && destination.id !== "mounted" ? destination.player || "" : "") || profile.name || I18n.tr("Player", I18n.rev)
    // A folder is "on this computer" only when it is the one picked by hand;
    // one on a detected card says so.
    readonly property string folderKind: mountedFolder ? I18n.tr("Folder on this computer", I18n.rev) : destination ? I18n.tr("Folder on a memory card", I18n.rev) : I18n.tr("Folder", I18n.rev)
    readonly property string reach: device.kind === "player" ? I18n.tr("Player over USB", I18n.rev) : device.kind === "card" ? I18n.tr("Memory card", I18n.rev) : device.kind === "folder" ? folderKind : ""
    readonly property string connection: [reach, held ? I18n.tr("Held by another program", I18n.rev) : connected ? I18n.tr("Connected", I18n.rev) : I18n.tr("Not connected", I18n.rev)].filter(Boolean).join(" · ")
    readonly property string storage: connected && destination ? [destination.storage, destination.capacity].filter(Boolean).join(" · ") : I18n.tr("Not readable yet", I18n.rev)
    readonly property var facts: [[I18n.tr("Profile", I18n.rev), profile.name || ""], [I18n.tr("Storage", I18n.rev), storage],
        [I18n.tr("Folder", I18n.rev), document.profile_folder || ""], [I18n.tr("Connection", I18n.rev), connection]].filter(pair => pair[1] !== "").reduce((all, pair) => all.concat(pair), [])
    implicitHeight: Math.max(drawing.height, column.y + column.implicitHeight)

    DeviceArt {
        id: drawing
        objectName: "deviceHeroArt"
        width: hero.folded ? DeviceLayout.artFoldedWidth : hero.narrow ? DeviceLayout.artCompactWidth : DeviceLayout.artWidth
        height: hero.folded ? DeviceLayout.artFoldedHeight : hero.narrow ? DeviceLayout.artCompactHeight : DeviceLayout.artHeight
        kind: hero.device.kind || hero.profile.kind || "player"
        picture: hero.document.device_picture ? hero.document.device_picture + "?v=" + (hero.document.device_picture_version || 0) : ""
        dim: !hero.connected
        editable: (hero.status.profile || "") !== "" && !hero.busy
        onPictureChosen: path => hero.pictureChosen(path)
        onGenericAsked: hero.genericAsked()
    }
    Column {
        id: column
        x: drawing.width + (hero.compact ? Metrics.gap16 : Metrics.gap24)
        y: Metrics.gap6
        width: Math.max(0, hero.width - x)
        spacing: Metrics.gap12
        Text {
            objectName: "deviceHeroName"
            width: parent.width
            text: hero.name
            textFormat: Text.PlainText
            elide: Text.ElideRight
            font.pointSize: Type.section
            font.weight: Type.heading
            font.letterSpacing: Type.sectionTracking
            color: Theme.color.textPrimary
            Accessible.role: Accessible.Heading
            Accessible.name: text
        }
        Text {
            objectName: "deviceHeroLine"
            visible: hero.compact
            width: parent.width
            text: [hero.profile.name, hero.document.profile_folder, hero.connection].filter(Boolean).join(" · ")
            textFormat: Text.PlainText
            elide: Text.ElideRight
            font.pointSize: Type.meta
            color: Theme.color.textSecondary
        }
        Grid {
            objectName: "deviceHeroFacts"
            visible: !hero.compact
            columns: 2
            columnSpacing: Metrics.gap14
            rowSpacing: Metrics.gap4
            Repeater {
                model: hero.facts
                Text {
                    required property var modelData
                    required property int index
                    width: index % 2 === 1 ? Math.min(implicitWidth, Math.max(0, column.width - x)) : implicitWidth // derived: the room left of the key column and its spacing
                    text: modelData
                    textFormat: Text.PlainText
                    elide: Text.ElideMiddle
                    font.pointSize: Type.row
                    color: index % 2 === 1 ? Theme.color.textPrimary : Theme.color.textSecondary
                }
            }
        }
        CapacityBar {
            objectName: "deviceHeroCapacity"
            visible: hero.connected && hero.device.loaded === true
            width: Math.min(parent.width, DeviceLayout.capacityWidth)
            space: hero.device.space || ({})
            adding: hero.reviewed ? Math.max(0, (hero.status.copy_bytes || 0) - (hero.status.removal_bytes || 0)) : 0
            addingText: hero.reviewed ? "+ " + (hero.status.copy_bytes_text || "") : ""
            freeText: hero.reviewed ? hero.status.available_after_text || "" : hero.device.space && hero.device.space.available_text ? I18n.trArgs("{} free", [hero.device.space.available_text], I18n.rev) : ""
            low: hero.reviewed && (hero.status.available_after || 0) === 0 && (hero.status.copy_bytes || 0) > 0
        }
    }
}
