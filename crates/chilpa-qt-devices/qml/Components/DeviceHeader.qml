import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// The screen's title and, on its line while they fit, one selector for the
// profile and its storage, Add storage, Manage profiles and Refresh connected
// players; under the title when they do not. The closed selector says the
// player and its storage, or that the profile's storage is not connected.
// Every control takes Tab and says its name; they wait while a task runs.
Item {
    id: head
    property var document: ({})
    property var status: ({})
    property bool busy: false
    signal profileAsked(string id)
    signal refreshAsked()
    signal createAsked()
    signal profilesAsked()
    readonly property var profiles: document.profiles || []
    readonly property bool wraps: width - tools.implicitWidth - Metrics.gap12 < DeviceLayout.selectWidth
    implicitHeight: wraps ? title.height + Metrics.gap8 + tools.height : Math.max(title.height, tools.height)

    Text {
        id: title
        width: head.wraps ? head.width : Math.max(0, head.width - tools.width - Metrics.gap12)
        text: I18n.tr("Device sync", I18n.rev)
        font.pointSize: Type.title
        font.weight: Type.bold
        font.letterSpacing: Type.titleTracking
        color: Theme.color.textPrimary
        elide: Text.ElideRight
        Accessible.role: Accessible.Heading
        Accessible.name: text
    }
    Row {
        id: tools
        x: head.wraps ? 0 : head.width - width
        y: head.wraps ? title.height + Metrics.gap8 : Math.max(0, (title.height - height) / 2) // derived: centered on the title's line
        spacing: Metrics.gap8
        SelectField {
            id: selector
            objectName: "deviceProfile"
            visible: head.document.has_profiles === true
            anchors.verticalCenter: parent.verticalCenter
            width: Math.max(0, Math.min(wholeWidth, DeviceLayout.selectWidth, head.width - add.width - refresh.width - (manage.visible ? manage.width + tools.spacing : 0) - tools.spacing * 2)) // derived: the room the buttons leave
            options: head.profiles.map(row => row.name)
            values: head.profiles.map(row => row.id)
            details: head.profiles.map(row => row.connected ? row.detail || row.folder || "" : I18n.tr("Offline", I18n.rev))
            briefs: head.profiles.map(row => row.connected ? row.detail || row.folder || row.name : I18n.trArgs("Not connected · {}", [row.name], I18n.rev))
            enabledOptions: head.document.profile_enabled || []
            rich: true
            value: head.status.profile || ""
            placeholder: I18n.tr("Choose a profile", I18n.rev)
            enabled: !head.busy
            Accessible.role: Accessible.ComboBox
            Accessible.name: I18n.tr("Profile", I18n.rev)
            Accessible.description: current >= 0 ? briefs[current] || "" : placeholder
            Accessible.onPressAction: if (enabled) show()
            onPicked: value => head.profileAsked(value)
        }
        PillButton {
            id: add
            objectName: "deviceAddStorage"
            anchors.verticalCenter: parent.verticalCenter
            text: I18n.tr("Add storage", I18n.rev)
            enabled: !head.busy
            Accessible.role: Accessible.Button
            Accessible.name: text
            Accessible.onPressAction: if (enabled) clicked()
            onClicked: head.createAsked()
        }
        BarIconButton { id: manage; objectName: "deviceManageProfiles"; anchors.verticalCenter: parent.verticalCenter; visible: head.document.has_profiles === true; glyph: Icons.settings; tip: I18n.tr("Manage profiles", I18n.rev); enabled: !head.busy; onClicked: head.profilesAsked() }
        BarIconButton { id: refresh; objectName: "deviceRefresh"; anchors.verticalCenter: parent.verticalCenter; glyph: Icons.refresh; tip: I18n.tr("Refresh connected players", I18n.rev); enabled: !head.busy; onClicked: head.refreshAsked() }
    }
    CutTextTips { watching: head }
}
