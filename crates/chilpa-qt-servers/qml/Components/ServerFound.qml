import QtQuick
import app.chilpa.servers
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The servers a search of this network found, for the address step: a media
// server's or a Jellyfin server's, each chosen by a click. A media server
// that found none says it may still be typed; a Jellyfin server is usually
// typed, so none found says nothing.
Column {
    id: search
    property string kind: ""
    property var setup: ({})
    property bool editing: false
    property bool preview: false
    property var found: []
    // The address typed or chosen now.
    property string chosen: ""
    signal picked(string address)
    spacing: Metrics.gap4
    Item {
        width: parent.width
        height: again.height
        Text {
            anchors.left: parent.left
            anchors.right: again.left
            anchors.verticalCenter: parent.verticalCenter
            // An edit searches only when asked: until then nothing is said found.
            text: search.setup.searching === true ? I18n.tr("Searching this network…", I18n.rev)
                : search.found.length > 0 || (!search.editing && search.kind === "dlna") ? I18n.tr("Found on this network", I18n.rev) : ""
            elide: Text.ElideRight
            font.pointSize: Type.small
            font.weight: Type.semibold
            color: Theme.color.textSecondary
        }
        PillButton {
            id: again
            objectName: "serverSearchAgain"
            anchors.right: parent.right
            kind: "ghost"
            glyph: Icons.refresh
            text: (search.editing || search.kind === "jellyfin") && search.found.length === 0 && search.setup.searching !== true
                ? I18n.tr("Search this network", I18n.rev) : I18n.tr("Search again", I18n.rev)
            enabled: !search.preview && search.setup.busy !== true && search.setup.step === "address"
            onClicked: Servers.begin("search")
        }
    }
    Repeater {
        model: search.found
        Rectangle {
            id: one
            required property var modelData
            required property int index
            objectName: "serverFound_" + index
            readonly property bool chosen: search.chosen === modelData.id
            width: search.width
            height: Math.max(Metrics.menuItemRich, lines.implicitHeight + Metrics.gap8 * 2) // derived: padding above and below
            radius: Metrics.radiusControl
            color: chosen ? Theme.color.rowSelected : pointer.containsMouse ? Theme.color.stateHover : Theme.color.fillField
            SourceIcon {
                id: icon
                x: Metrics.gap10
                anchors.verticalCenter: parent.verticalCenter
                width: Metrics.iconNav
                height: width
                sourceInfo: ({icon: search.kind})
            }
            Column {
                id: lines
                anchors.left: icon.right
                anchors.leftMargin: Metrics.gap10
                anchors.right: parent.right
                anchors.rightMargin: Metrics.gap10
                anchors.verticalCenter: parent.verticalCenter
                Text { width: parent.width; text: one.modelData.name; textFormat: Text.PlainText; wrapMode: Text.WordWrap; font.pointSize: Type.body; color: Theme.color.textPrimary }
                Text { width: parent.width; text: one.modelData.detail; textFormat: Text.PlainText; wrapMode: Text.WordWrap; font.pointSize: Type.small; color: Theme.color.textSecondary }
            }
            MouseArea {
                id: pointer
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: search.picked(one.modelData.id)
            }
        }
    }
    Text {
        objectName: "serverNoneAnswered"
        visible: search.kind === "dlna" && search.setup.searching !== true && search.found.length === 0 && !search.editing
        width: parent.width
        text: I18n.tr("No media server answered the search. Some do not answer searches: type its address below, such as 192.168.0.20:8200.", I18n.rev)
        wrapMode: Text.WordWrap
        font.pointSize: Type.small
        color: Theme.color.textTertiary
    }
}
