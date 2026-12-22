import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives" as P
import "../Components"

// The native plugins installed, then what the repositories offer that is
// not installed or is newer, in a single scroll. Installed, an offer waits
// switched off.
Flickable {
    id: tab
    objectName: "nativePluginsTab"
    required property var controller
    readonly property var installed: controller.installedRows.filter(p => !p.origin)
    readonly property var offered: controller.view.native_catalog || []
    contentHeight: column.height
    // The last rows scroll clear of a floating player.
    bottomMargin: Metrics.contentBottom
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: P.ViewportScrollBar { gutter: -Metrics.gap8; bottomClearance: Metrics.floatingPlayerClearance }
    Column {
        id: column
        width: tab.width - Metrics.gap12
        spacing: Metrics.gap8
        Text {
            objectName: "processPluginsUnavailable"
            readonly property var processPlugins: tab.controller.view.process_plugins || ({})
            visible: processPlugins.available === false
            width: column.width
            text: processPlugins.reason || ""
            textFormat: Text.PlainText
            wrapMode: Text.WordWrap
            color: Theme.color.statusWarning
            font.pointSize: Type.body
        }
        Text {
            visible: tab.installed.length > 0
            text: I18n.tr("Installed", I18n.rev)
            font.pointSize: Type.titleSmall
            color: Theme.color.textPrimary
        }
        Repeater {
            objectName: "installedNativePlugins"
            model: tab.installed
            delegate: PluginRow {
                required property var modelData
                width: column.width
                plugin: modelData
                installed: true
                enabled: !tab.controller.view.busy
                onMoved: position => tab.controller.command("sidebar_position", {id: modelData.id, position: position})
                onSettings: tab.controller.settings(modelData)
                onOpened: Navigation.goKey("pluginDownloads", modelData.id)
                onSwitched: (on) => tab.controller.command(on ? "review_permissions" : "disable", {id: modelData.id})
            }
        }
        Text {
            visible: tab.offered.length > 0
            topPadding: tab.installed.length > 0 ? Metrics.gap12 : 0
            text: I18n.tr("Available", I18n.rev)
            font.pointSize: Type.titleSmall
            color: Theme.color.textPrimary
        }
        Repeater {
            model: tab.offered
            delegate: Item {
                required property var modelData
                objectName: "nativeCatalogRow"
                width: column.width
                height: Metrics.settingsRow
                Column {
                    anchors.left: parent.left
                    anchors.right: actions.left
                    anchors.rightMargin: Metrics.gap12
                    anchors.verticalCenter: parent.verticalCenter
                    Row {
                        width: parent.width
                        spacing: Metrics.gap8
                        Text { width: Math.min(implicitWidth, parent.width - (offerThirdParty.visible ? offerThirdParty.width + parent.spacing : 0)); text: modelData.name + "  " + modelData.version; elide: Text.ElideRight; color: Theme.color.textPrimary; font.pointSize: Type.body }
                        ThirdPartyTag { id: offerThirdParty; anchors.verticalCenter: parent.verticalCenter; by: modelData.third_party_by || ""; visible: modelData.third_party === true }
                    }
                    Text { width: parent.width; text: modelData.problem || modelData.unavailable || modelData.description; elide: Text.ElideRight; color: modelData.problem || modelData.unavailable ? Theme.color.statusWarning : Theme.color.textSecondary; font.pointSize: Type.meta }
                }
                // The action, and under it a small link to the versions the
                // list does not show: one row per plugin keeps the list short.
                Column {
                    id: actions
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: Metrics.gap2
                    P.PillButton {
                        id: get
                        objectName: "nativeOfferAction"
                        anchors.right: parent.right
                        text: modelData.update ? I18n.tr("Update", I18n.rev) : I18n.tr("Install", I18n.rev)
                        enabled: !tab.controller.view.busy && !modelData.problem && !modelData.unavailable
                        onClicked: tab.controller.installNative(modelData)
                    }
                    Text {
                        id: older
                        objectName: "olderVersionsButton"
                        signal clicked()
                        anchors.right: parent.right
                        visible: (modelData.older || []).length > 0
                        activeFocusOnTab: visible
                        text: I18n.tr("Show older versions", I18n.rev)
                        font.pointSize: Type.micro
                        font.underline: pointer.containsMouse || activeFocus
                        color: pointer.containsMouse || activeFocus ? Theme.color.textPrimary : Theme.color.textTertiary
                        Accessible.role: Accessible.Link
                        Accessible.name: text
                        Accessible.onPressAction: clicked()
                        Keys.onReturnPressed: clicked()
                        Keys.onEnterPressed: clicked()
                        Keys.onSpacePressed: clicked()
                        onClicked: { olderVersions.plugin = modelData; olderVersions.open() }
                        MouseArea {
                            id: pointer
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: older.clicked()
                        }
                    }
                }
            }
        }
    }
    PluginOlderVersions { id: olderVersions; controller: tab.controller }
}
