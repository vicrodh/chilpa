import QtQuick
import QtQuick.Controls.Basic as Controls
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/LocalPaths.js" as LocalPaths
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"
import "../Theme"

// Add a storage profile, in the body: choose one of the storages connected
// now, name the profile, give the folder Chilpa writes in (a name on a
// player or a card; a folder chosen on this computer), and save. A storage
// that cannot be written is shown but cannot be chosen. The storages are one
// group of choices: one Tab stop, and the arrows choose the next one. Back
// leaves the form while there is a profile to go back to; it waits while a
// task runs, whose Cancel the screen shows.
Flickable {
    id: form
    property var document: ({})
    property var status: ({})
    property bool busy: false
    property string chosenFolder: ""
    readonly property var destinations: document.destinations || []
    readonly property var chosen: destinations.find(row => row.id === status.destination) || null
    readonly property bool mounted: (status.destination || "") === "mounted"
    readonly property bool canSave: !busy && chosen !== null && chosen.writable !== false && name.text.trim() !== ""
        && (mounted ? chosenFolder !== "" : folder.text.trim() !== "")
    // Set while a sandbox hides memory cards: how to reach one anyway.
    readonly property string removableNotice: document.removable_notice || ""
    // The art beside the steps while they keep two selectors' width; above them, smaller, otherwise.
    readonly property bool beside: page.width - DeviceLayout.artWidth - Metrics.gap24 >= DeviceLayout.selectWidth * 2 // derived: two selectors beside the art
    signal createAsked(string name, string folder)
    signal destinationAsked(string id)
    signal dismissed()
    contentWidth: width
    contentHeight: page.height + Metrics.gap16
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    Controls.ScrollBar.vertical: ViewportScrollBar {}

    function kindText(kind) { return ({ player: I18n.tr("Player", I18n.rev), card: I18n.tr("Memory card", I18n.rev), folder: I18n.tr("Folder", I18n.rev) })[kind] || "" }

    component Caption: Text { font.capitalization: Font.AllUppercase; font.pointSize: Type.label; font.weight: Type.semibold; font.letterSpacing: Type.labelTracking; color: Theme.color.textSecondary }
    component Hint: Text { font.pointSize: Type.small; color: Theme.color.textSecondary }
    component FormButton: PillButton { Accessible.role: Accessible.Button; Accessible.name: text; Accessible.onPressAction: if (enabled) clicked() }
    Column {
        id: page
        width: parent.width - Metrics.gap16
        spacing: Metrics.gap22
        Column {
            width: parent.width
            spacing: Metrics.gap4
            Text { width: parent.width; text: I18n.tr("Add a storage profile", I18n.rev); wrapMode: Text.WordWrap; font.pointSize: Type.section; font.weight: Type.heading; color: Theme.color.textPrimary; Accessible.role: Accessible.Heading; Accessible.name: text }
            Text { width: parent.width; text: I18n.tr("Connect a player or memory card. Save a profile for each storage.", I18n.rev); wrapMode: Text.WordWrap; font.pointSize: Type.body; color: Theme.color.textSecondary }
        }
        Flow {
            width: parent.width
            spacing: Metrics.gap24
            DeviceArt {
                objectName: "devicePairingArt"
                kind: form.chosen ? form.chosen.kind || "player" : "player"
                width: form.beside ? DeviceLayout.artWidth : DeviceLayout.artCompactWidth
                height: form.beside ? DeviceLayout.artHeight : DeviceLayout.artCompactHeight
            }
            Column {
                id: fields
                width: form.beside ? Math.min(Metrics.articleWidth, page.width - DeviceLayout.artWidth - Metrics.gap24) : page.width
                spacing: Metrics.gap22
                Column {
                    id: storages
                    objectName: "deviceStorageOptions"
                    width: parent.width
                    spacing: Metrics.gap2
                    // One Tab stop for the group: the storage chosen, or the first one that can be.
                    readonly property int stop: {
                        const at = form.destinations.findIndex(row => row.id === form.status.destination && row.writable !== false)
                        return at >= 0 ? at : form.destinations.findIndex(row => row.writable !== false)
                    }
                    Accessible.role: Accessible.Grouping
                    Accessible.name: heading.text
                    // The keyboard moves first: the choice publishes at once, and moves the Tab stop with it.
                    function choose(at, moving) {
                        const row = form.destinations[at]
                        if (!row || row.writable === false || form.busy) return
                        const item = options.itemAt(at)
                        if (moving && item) item.forceActiveFocus()
                        if (row.id !== form.status.destination) form.destinationAsked(row.id)
                    }
                    // The arrows choose the next storage that can be written, as a group of radio buttons does.
                    function step(from, by) {
                        for (let at = from + by; at >= 0 && at < form.destinations.length; at += by) {
                            if (form.destinations[at].writable !== false) { choose(at, true); return }
                        }
                    }
                    Caption { id: heading; text: I18n.tr("1 · Choose the storage", I18n.rev); bottomPadding: Metrics.gap6 }
                    Text {
                        objectName: "devicePairingEmpty"
                        width: parent.width
                        visible: form.destinations.length === 0 && !form.busy
                        text: I18n.tr("No storage is connected. Connect a player or memory card, then refresh.", I18n.rev)
                        wrapMode: Text.WordWrap
                        font.pointSize: Type.body
                        color: Theme.color.textSecondary
                    }
                    Repeater {
                        id: options
                        model: form.destinations
                        Item {
                            id: option
                            required property var modelData
                            required property int index
                            readonly property bool chosen: modelData.id === form.status.destination
                            readonly property bool usable: modelData.writable !== false
                            readonly property string title: modelData.id === "mounted" ? I18n.tr("Folder on this computer", I18n.rev) : modelData.name || ""
                            readonly property string detail: modelData.id === "mounted" ? modelData.storage || "" : modelData.detail || ""
                            readonly property string why: usable ? "" : I18n.tr("This storage is read-only.", I18n.rev)
                            objectName: "deviceStorageOption_" + modelData.id
                            width: fields.width
                            height: DeviceLayout.rowHeight
                            enabled: usable && !form.busy
                            opacity: usable ? 1 : Metrics.disabledOpacity
                            // The stop stays on the option that has the keyboard until it leaves it.
                            activeFocusOnTab: index === storages.stop || activeFocus
                            Accessible.role: Accessible.RadioButton
                            Accessible.name: [title, detail, form.kindText(modelData.kind), why].filter(Boolean).join(", ")
                            Accessible.checkable: true
                            Accessible.checked: chosen
                            Accessible.onPressAction: storages.choose(index, false)
                            Accessible.onToggleAction: storages.choose(index, false)
                            Keys.onPressed: event => {
                                if (event.key === Qt.Key_Space || event.key === Qt.Key_Return || event.key === Qt.Key_Enter) { if (!event.isAutoRepeat) storages.choose(index, false) }
                                else if (event.key === Qt.Key_Up || event.key === Qt.Key_Left) storages.step(index, -1)
                                else if (event.key === Qt.Key_Down || event.key === Qt.Key_Right) storages.step(index, 1)
                                else return
                                event.accepted = true
                            }
                            ListRowSurface { id: surface; anchors.fill: parent; listMode: false; radius: Metrics.radiusItem; selected: option.chosen; hovered: area.containsMouse }
                            FocusRing { control: surface; visible: option.activeFocus }
                            Icon { id: mark; x: Metrics.gap10; anchors.verticalCenter: parent.verticalCenter; glyph: option.chosen ? Icons.circleDotFilled : Icons.circle; filled: option.chosen; size: Metrics.iconMd; color: option.chosen ? Theme.color.accent : Theme.color.textSecondary }
                            Column {
                                x: mark.x + mark.width + Metrics.gap12
                                width: Math.max(0, parent.width - x - (kindLabel.visible ? kindLabel.width + Metrics.gap12 : 0) - Metrics.gap10)
                                anchors.verticalCenter: parent.verticalCenter
                                Text { objectName: "deviceStorageTitle"; width: parent.width; text: option.title; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.body; font.weight: Type.medium; color: Theme.color.textPrimary }
                                Text { width: parent.width; visible: text !== ""; text: [option.detail, option.why].filter(Boolean).join(" · "); textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.meta; color: Theme.color.textSecondary }
                            }
                            // On a narrow form the art and the accessible name say the kind.
                            Caption { id: kindLabel; visible: form.beside; anchors.right: parent.right; anchors.rightMargin: Metrics.gap10; anchors.verticalCenter: parent.verticalCenter; text: form.kindText(option.modelData.kind) }
                            MouseArea { id: area; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: storages.choose(option.index, false) }
                        }
                    }
                }
                Column {
                    width: parent.width
                    spacing: Metrics.gap14
                    Caption { text: I18n.tr("2 · Name it", I18n.rev) }
                    Column {
                        width: Math.min(parent.width, DeviceLayout.selectWidth + Metrics.contentX)
                        spacing: Metrics.gap4
                        Hint { text: I18n.tr("Profile name", I18n.rev) }
                        TextField { id: name; objectName: "deviceProfileName"; width: parent.width; placeholder: I18n.tr("A name for this memory", I18n.rev); enabled: !form.busy; Accessible.name: I18n.tr("Profile name", I18n.rev) }
                    }
                    Column {
                        visible: !form.mounted
                        width: Math.min(parent.width, DeviceLayout.selectWidth + Metrics.contentX)
                        spacing: Metrics.gap4
                        Hint { text: I18n.tr("Music folder", I18n.rev) }
                        TextField { id: folder; objectName: "deviceManagedFolder"; width: parent.width; text: "Chilpa"; enabled: !form.busy; Accessible.name: I18n.tr("Music folder", I18n.rev) }
                        Hint { width: parent.width; wrapMode: Text.WordWrap; text: I18n.tr("Chilpa only writes inside this folder.", I18n.rev) }
                    }
                    Column {
                        visible: form.mounted
                        width: parent.width
                        spacing: Metrics.gap4
                        Hint { text: I18n.tr("Folder on the memory card", I18n.rev) }
                        Hint { objectName: "deviceRemovableNotice"; width: parent.width; visible: form.removableNotice !== ""; text: form.removableNotice; textFormat: Text.PlainText; wrapMode: Text.WordWrap }
                        FormButton { objectName: "deviceChooseFolder"; text: I18n.tr("Choose a folder…", I18n.rev); maximumWidth: parent.width; enabled: !form.busy; onClicked: SystemDialogs.pickFolder("devicePairing", I18n.tr("Choose a folder on the memory card", I18n.rev), "") }
                        Hint { objectName: "deviceChosenFolder"; width: parent.width; visible: text !== ""; text: LocalPaths.fromUrl(form.chosenFolder); textFormat: Text.PlainText; elide: Text.ElideMiddle }
                    }
                }
                Flow {
                    width: parent.width
                    spacing: Metrics.gap8
                    FormButton {
                        objectName: "deviceCreateProfile"
                        kind: "primary"
                        text: I18n.tr("Save profile", I18n.rev)
                        maximumWidth: parent.width
                        enabled: form.canSave
                        onClicked: if (form.canSave) form.createAsked(name.text, form.mounted ? form.chosenFolder : folder.text)
                    }
                    // Back, not Cancel: the Cancel on screen while a task runs stops the task.
                    FormButton { objectName: "devicePairingBack"; visible: form.document.has_profiles === true; text: I18n.tr("Back", I18n.rev); maximumWidth: parent.width; enabled: !form.busy; onClicked: form.dismissed() }
                }
            }
        }
    }
    Connections { target: SystemDialogs; function onChosen(asker, path) { if (asker === "devicePairing") form.chosenFolder = path } }
}
