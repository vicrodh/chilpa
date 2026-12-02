import QtQuick
import QtQuick.Controls.Basic as Controls
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"
import "../Components"

// The saved profiles in a flat table: each profile with where it lives, its
// status and removing it. Offline profiles show on request. Removing one
// forgets it on this computer; the storage is not opened or changed. A narrow
// window keeps the status dot in its column and says the status in the
// profile's second line.
Modal {
    id: dialog
    objectName: "deviceProfiles"
    property var rows: []
    property bool busy: false
    property bool showOffline: false
    // Narrow by the modal's own width, which follows the window, not the screen beside the sidebar.
    readonly property bool narrow: width < DeviceLayout.selectWidth * 2 // derived: a name and a status column, each as wide as a selector
    readonly property var displayedRows: visible ? rows.filter(row => showOffline || row.connected) : []
    signal forgetAsked(string id)
    preferredWidth: Math.min(Metrics.settingsMaxWidth, parent ? parent.width - Metrics.modalInsets : Metrics.settingsMaxWidth)
    onOpened: showOffline = false

    Column {
        width: parent.width
        spacing: Metrics.gap12
        Text { text: I18n.tr("Manage profiles", I18n.rev); font.pointSize: Type.titleSmall; font.weight: Type.bold; color: Theme.color.textPrimary }
        CircleCheck {
            objectName: "deviceShowOfflineProfiles"; text: I18n.tr("Show offline profiles", I18n.rev); checked: dialog.showOffline; onClicked: dialog.showOffline = checked
            Accessible.role: Accessible.CheckBox
            Accessible.name: text
            Accessible.checkable: true
            Accessible.checked: checked
            Accessible.onToggleAction: toggle()
        }
        Item {
            id: table
            objectName: "deviceProfilesTable"
            width: parent.width
            height: header.height + Metrics.hairline + Math.min(DeviceLayout.galleryHeight, Math.max(DeviceLayout.rowHeight, dialog.displayedRows.length * DeviceLayout.rowHeight))
            readonly property real statusWidth: dialog.narrow ? DeviceLayout.swatch + Metrics.gap16 : Math.min(DeviceLayout.sizeWidth * 2, width / 3) // derived: the dot and its gaps, or room for each column
            readonly property real actionWidth: Metrics.button32 + Metrics.gap16
            Row {
                id: header
                objectName: "deviceProfilesHeader"
                width: parent.width
                height: DeviceLayout.tableHeader
                Text { width: Math.max(0, parent.width - table.statusWidth - table.actionWidth); height: parent.height; leftPadding: Metrics.gap8; verticalAlignment: Text.AlignVCenter; text: I18n.tr("Profile", I18n.rev); elide: Text.ElideRight; font.capitalization: Font.AllUppercase; font.pointSize: Type.label; font.weight: Type.semibold; font.letterSpacing: Type.labelTracking; color: Theme.color.textSecondary }
                Text { width: table.statusWidth; height: parent.height; verticalAlignment: Text.AlignVCenter; text: dialog.narrow ? "" : I18n.tr("Status", I18n.rev); elide: Text.ElideRight; font.capitalization: Font.AllUppercase; font.pointSize: Type.label; font.weight: Type.semibold; font.letterSpacing: Type.labelTracking; color: Theme.color.textSecondary }
                Text { width: table.actionWidth; height: parent.height; verticalAlignment: Text.AlignVCenter; horizontalAlignment: Text.AlignHCenter; text: I18n.tr("Action", I18n.rev); elide: Text.ElideRight; font.capitalization: Font.AllUppercase; font.pointSize: Type.label; font.weight: Type.semibold; font.letterSpacing: Type.labelTracking; color: Theme.color.textSecondary }
            }
            Rectangle { y: header.height; width: parent.width; height: Metrics.hairline; color: Theme.color.strokeHairline }
            KeyedModel { id: profiles; keyField: "id"; items: dialog.displayedRows }
            ListView {
                id: list
                objectName: "deviceProfileList"
                y: header.height + Metrics.hairline
                width: parent.width - Metrics.gap16
                height: parent.height - y
                clip: true
                model: profiles
                boundsBehavior: Flickable.StopAtBounds
                Controls.ScrollBar.vertical: ViewportScrollBar { gutter: Metrics.gap4 }
                delegate: Item {
                    id: row
                    required property var entry
                    required property int index
                    width: list.width
                    height: DeviceLayout.rowHeight
                    readonly property string statusText: row.entry.connected ? I18n.tr("Connected", I18n.rev) : I18n.tr("Offline", I18n.rev)
                    ListRowSurface { anchors.fill: parent; rowIndex: row.index }
                    Column {
                        x: Metrics.gap8
                        width: Math.max(0, parent.width - x - table.statusWidth - table.actionWidth)
                        anchors.verticalCenter: parent.verticalCenter
                        Text { width: parent.width; text: row.entry.name || ""; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.body; font.weight: Type.medium; color: row.entry.connected ? Theme.color.textPrimary : Theme.color.textTertiary }
                        Text { objectName: "deviceProfileDetail"; width: parent.width; visible: text !== ""; text: [dialog.narrow ? row.statusText : "", row.entry.detail, row.entry.folder].filter(Boolean).join(" · "); textFormat: Text.PlainText; elide: Text.ElideMiddle; font.pointSize: Type.meta; color: Theme.color.textSecondary }
                    }
                    Row {
                        x: parent.width - table.statusWidth - table.actionWidth
                        width: table.statusWidth
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: Metrics.gap6
                        Rectangle {
                            objectName: "deviceProfileDot"
                            anchors.verticalCenter: parent.verticalCenter
                            width: DeviceLayout.swatch
                            height: DeviceLayout.swatch
                            radius: width / 2 // derived: a dot
                            color: row.entry.connected ? Theme.color.statusPositive : Theme.color.textTertiary
                        }
                        Text { objectName: "deviceProfileStatus"; visible: !dialog.narrow; text: row.statusText; elide: Text.ElideRight; font.pointSize: Type.small; color: Theme.color.textSecondary }
                    }
                    BarIconButton {
                        objectName: "deviceRemoveProfile"
                        x: parent.width - table.actionWidth + (table.actionWidth - width) / 2 // derived: center the action in its column
                        anchors.verticalCenter: parent.verticalCenter
                        glyph: Icons.trash
                        tip: I18n.tr("Remove saved profile", I18n.rev)
                        Accessible.name: (row.entry.name || "") === "" ? tip : tip + ", " + row.entry.name
                        enabled: !dialog.busy
                        onClicked: { list.forceActiveFocus(); dialog.forgetAsked(row.entry.id) }
                    }
                }
            }
            Text { anchors.centerIn: list; visible: !dialog.displayedRows.length; text: dialog.showOffline ? I18n.tr("No saved profiles", I18n.rev) : I18n.tr("No connected profiles", I18n.rev); font.pointSize: Type.body; color: Theme.color.textSecondary }
        }
        Text { objectName: "deviceProfilesNote"; width: parent.width; wrapMode: Text.WordWrap; text: I18n.tr("Removing a profile forgets it on this computer. The music and the mark on the storage stay.", I18n.rev); font.pointSize: Type.small; color: Theme.color.textSecondary }
        PillButton { objectName: "deviceProfilesClose"; anchors.right: parent.right; text: I18n.tr("Close", I18n.rev); Accessible.role: Accessible.Button; Accessible.name: text; Accessible.onPressAction: clicked(); onClicked: dialog.close() }
    }
}
