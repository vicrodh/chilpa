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
// that cannot be written is shown but cannot be chosen; one with profiles
// names them, and a folder one of them keeps holds Save with that reason. The storages are one
// group of choices: one Tab stop, and the arrows choose the next one. The
// choice stays in the form: only Save makes it the active storage and pairs
// it, so looking through the storages leaves a ready review alone. Back
// leaves the form while there is a profile to go back to; it waits while a
// task runs, whose Cancel the screen shows. On a short window the field or
// button the keyboard reaches scrolls into sight.
Flickable {
    id: form
    property var document: ({})
    property bool busy: false
    // A narrow window keeps the drawing small, over the steps.
    property bool narrow: false
    // The storage chosen here; the active one changes only with Save.
    property string choice: ""
    property string chosenFolder: ""
    readonly property var destinations: document.destinations || []
    readonly property var chosen: destinations.find(row => row.id === choice) || null
    readonly property bool mounted: choice === "mounted"
    // The folder this form would pair: a path chosen on this computer, a folder name on a player or a card.
    readonly property string wanted: mounted ? LocalPaths.fromUrl(chosenFolder) : folder.text.trim()
    // The profile already saved on the chosen storage and folder, by the facade's list: pairing it
    // again would fail, so Save waits and says why. A player or a card compares names as FAT and
    // exFAT do, Unicode lowercase a character at a time, as the engine does; a name two profiles
    // share in different case still matches only exactly. A folder on this computer is its path.
    readonly property var taken: {
        const key = text => String(text || "").trim().replace(/\\/g, "/").replace(/\/+/g, "/").replace(/^\/|\/$/g, "")
        const fold = text => Array.from(text).map(letter => letter.toLowerCase()).join("")
        const wantedKey = key(wanted)
        if (!chosen || wantedKey === "") return null
        const rows = (chosen.managed || []).filter(row => key(row.folder) !== "")
        const exact = rows.find(row => key(row.folder) === wantedKey) || null
        if (exact || mounted) return exact
        const folded = rows.filter(row => fold(key(row.folder)) === fold(wantedKey))
        return folded.length === 1 ? folded[0] : null
    }
    readonly property string takenText: taken ? I18n.trArgs("{} already manages this folder.", [taken.name || ""], I18n.rev) : ""
    readonly property bool canSave: !busy && chosen !== null && chosen.writable !== false && name.text.trim() !== "" && wanted !== "" && taken === null
    // Set while a sandbox hides memory cards: how to reach one anyway.
    readonly property string removableNotice: document.removable_notice || ""
    // The art beside the steps while they keep two selectors' width; above them, smaller, otherwise.
    readonly property bool beside: !narrow && page.width - DeviceLayout.artWidth - Metrics.gap24 >= DeviceLayout.selectWidth * 2 // derived: two selectors beside the art
    // What has the keyboard inside the form is kept in sight, with a gap around it.
    readonly property Item focused: Window.activeFocusItem
    onFocusedChanged: reveal(focused)
    function reveal(item) {
        let inside = false
        for (let at = item; at && !inside; at = at.parent) inside = at === page
        if (!inside) return
        const top = item.mapToItem(page, 0, 0).y, bottom = top + item.height
        if (top < contentY) contentY = Math.max(0, top - Metrics.gap8)
        else if (bottom > contentY + height) contentY = Math.min(Math.max(0, contentHeight - height), bottom - height + Metrics.gap8)
    }
    signal createAsked(string id, string name, string folder)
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
                    // One Tab stop for the group, by storage: the one chosen, or the first that can be.
                    readonly property string stop: (form.destinations.find(row => row.id === form.choice && row.writable !== false)
                        || form.destinations.find(row => row.writable !== false) || {}).id || ""
                    Accessible.role: Accessible.Grouping
                    Accessible.name: heading.text
                    // The keyboard moves first, then the choice and the Tab stop with it.
                    function choose(option, moving) {
                        if (!option || !option.usable) return
                        if (moving) option.forceActiveFocus()
                        form.choice = option.entry.id
                    }
                    // The arrows choose the next storage on screen that can be written, as a group of radio buttons does.
                    function step(from, by) {
                        for (let at = from + by; at >= 0 && at < options.count; at += by) {
                            const option = options.itemAt(at)
                            if (option && option.usable) { choose(option, true); return }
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
                    // Keyed by storage: a catalog published again keeps each row, and the keyboard on it.
                    KeyedModel { id: rows; keyField: "id"; items: form.destinations }
                    Repeater {
                        id: options
                        model: rows
                        Item {
                            id: option
                            required property var entry
                            required property int index
                            readonly property bool chosen: entry.id === form.choice
                            readonly property bool usable: entry.writable !== false
                            readonly property bool manual: entry.id === "mounted"
                            readonly property string title: manual ? I18n.tr("Folder on this computer", I18n.rev) : entry.name || ""
                            readonly property string detail: manual ? entry.storage || "" : entry.detail || ""
                            // The profiles already saved on this storage; the folder choice is not one storage.
                            readonly property var owners: manual ? [] : (entry.managed || []).map(row => row.name).filter(Boolean)
                            readonly property string saved: owners.length > 0 ? I18n.trArgs("Saved as {}", [owners.join(", ")], I18n.rev) : ""
                            readonly property string why: usable ? "" : I18n.tr("This storage is read-only.", I18n.rev)
                            objectName: "deviceStorageOption_" + entry.id
                            width: fields.width
                            height: DeviceLayout.rowHeight
                            // Choosing stays open while a task runs: it changes nothing until Save.
                            enabled: usable
                            opacity: usable ? 1 : Metrics.disabledOpacity
                            // The stop stays on the option that has the keyboard until it leaves it.
                            activeFocusOnTab: entry.id === storages.stop || activeFocus
                            Accessible.role: Accessible.RadioButton
                            Accessible.name: [title, detail, saved, form.kindText(entry.kind), why].filter(Boolean).join(", ")
                            Accessible.checkable: true
                            Accessible.checked: chosen
                            Accessible.onPressAction: storages.choose(option, false)
                            Accessible.onToggleAction: storages.choose(option, false)
                            Keys.onPressed: event => {
                                if (event.key === Qt.Key_Space || event.key === Qt.Key_Return || event.key === Qt.Key_Enter) { if (!event.isAutoRepeat) storages.choose(option, false) }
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
                                Text { objectName: "deviceStorageDetail"; width: parent.width; visible: text !== ""; text: [option.detail, option.saved, option.why].filter(Boolean).join(" · "); textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.meta; color: Theme.color.textSecondary }
                            }
                            // On a narrow form the art and the accessible name say the kind.
                            Caption { id: kindLabel; visible: form.beside; anchors.right: parent.right; anchors.rightMargin: Metrics.gap10; anchors.verticalCenter: parent.verticalCenter; text: form.kindText(option.entry.kind) }
                            MouseArea { id: area; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: storages.choose(option, false) }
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
                        TextField { id: name; objectName: "deviceProfileName"; width: parent.width; placeholder: I18n.tr("A name for this memory", I18n.rev); Accessible.name: I18n.tr("Profile name", I18n.rev) }
                    }
                    Column {
                        visible: !form.mounted
                        width: Math.min(parent.width, DeviceLayout.selectWidth + Metrics.contentX)
                        spacing: Metrics.gap4
                        Hint { text: I18n.tr("Music folder", I18n.rev) }
                        TextField { id: folder; objectName: "deviceManagedFolder"; width: parent.width; text: "Chilpa"; Accessible.name: I18n.tr("Music folder", I18n.rev) }
                        Hint { objectName: "deviceFolderNote"; width: parent.width; wrapMode: Text.WordWrap; text: I18n.tr("Chilpa copies only into this folder. Files elsewhere leave only when you choose them and approve.", I18n.rev) }
                    }
                    Column {
                        visible: form.mounted
                        width: parent.width
                        spacing: Metrics.gap4
                        Hint { objectName: "deviceFolderLabel"; text: I18n.tr("Folder", I18n.rev) }
                        Hint { objectName: "deviceRemovableNotice"; width: parent.width; visible: form.removableNotice !== ""; text: form.removableNotice; textFormat: Text.PlainText; wrapMode: Text.WordWrap }
                        FormButton { objectName: "deviceChooseFolder"; text: I18n.tr("Choose a folder…", I18n.rev); maximumWidth: parent.width; enabled: !form.busy; onClicked: SystemDialogs.pickFolder("devicePairing", I18n.tr("Choose a folder", I18n.rev), "") }
                        Hint { objectName: "deviceChosenFolder"; width: parent.width; visible: text !== ""; text: LocalPaths.fromUrl(form.chosenFolder); textFormat: Text.PlainText; elide: Text.ElideMiddle }
                    }
                }
                Text { objectName: "devicePairingTaken"; width: parent.width; visible: form.taken !== null; text: form.takenText; textFormat: Text.PlainText; wrapMode: Text.WordWrap; font.pointSize: Type.small; color: Theme.color.statusNegative }
                Flow {
                    width: parent.width
                    spacing: Metrics.gap8
                    FormButton {
                        objectName: "deviceCreateProfile"
                        kind: "primary"
                        text: I18n.tr("Save profile", I18n.rev)
                        maximumWidth: parent.width
                        enabled: form.canSave
                        Accessible.description: form.takenText
                        onClicked: if (form.canSave) form.createAsked(form.choice, name.text, form.mounted ? form.chosenFolder : form.wanted)
                    }
                    // Back, not Cancel: the Cancel on screen while a task runs stops the task.
                    FormButton { objectName: "devicePairingBack"; visible: form.document.has_profiles === true; text: I18n.tr("Back", I18n.rev); maximumWidth: parent.width; enabled: !form.busy; onClicked: form.dismissed() }
                }
            }
        }
    }
    Connections { target: SystemDialogs; function onChosen(asker, path) { if (asker === "devicePairing") form.chosenFolder = path } }
}
