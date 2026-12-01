import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The storages connected now besides the profile's own: switch to the profile
// that owns one, use one this profile owns too, or add one as a storage.
// `rows` are the catalog's destinations and `profiles` its profiles.
Column {
    id: list
    property var rows: []
    property var profiles: []
    property string current
    property bool busy: false
    signal profileAsked(string id)
    signal destinationAsked(string id)
    signal addAsked(string id)
    spacing: Metrics.gap10
    visible: rows.length > 0
    height: visible ? implicitHeight : 0

    Text {
        text: I18n.tr("Connected now", I18n.rev)
        font.capitalization: Font.AllUppercase
        font.pointSize: Type.label
        font.weight: Type.semibold
        font.letterSpacing: Type.labelTracking
        color: Theme.color.textSecondary
        Accessible.role: Accessible.Heading
        Accessible.name: text
    }
    Repeater {
        model: list.rows
        Flow {
            id: line
            required property var modelData
            required property int index
            readonly property var owner: list.profiles.find(profile => profile.id === modelData.profile) || null
            readonly property bool mine: list.current !== "" && modelData.profile === list.current
            readonly property string who: modelData.player || modelData.name || ""
            width: list.width
            spacing: Metrics.gap12
            Text { width: Math.min(implicitWidth, list.width); height: Metrics.pillHeight; verticalAlignment: Text.AlignVCenter; text: line.who; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.body; font.weight: Type.medium; color: Theme.color.textPrimary }
            Text { width: Math.min(implicitWidth, list.width); height: Metrics.pillHeight; verticalAlignment: Text.AlignVCenter; text: [line.modelData.storage, line.modelData.detail].filter(Boolean).join(" · "); textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.small; color: Theme.color.textSecondary }
            PillButton {
                objectName: "deviceConnectedAction_" + line.index
                text: line.mine ? I18n.tr("Use this storage", I18n.rev) : line.owner ? I18n.trArgs("Switch to {}", [line.owner.name], I18n.rev) : I18n.tr("Add as storage", I18n.rev)
                maximumWidth: list.width
                enabled: !list.busy && line.modelData.writable !== false
                Accessible.role: Accessible.Button
                Accessible.name: [text, line.who].filter(Boolean).join(": ")
                Accessible.onPressAction: clicked()
                onClicked: {
                    if (line.mine) list.destinationAsked(line.modelData.id)
                    else if (line.owner) list.profileAsked(line.owner.id)
                    else list.addAsked(line.modelData.id)
                }
            }
        }
    }
}
