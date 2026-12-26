import QtQuick
import QtQuick.Controls.Basic
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/discovery/qml/Components"
import "../Components"

// A record's label, and the sites that write about it.
Column {
    id: addresses

    // `{name, target, key}`, or null.
    property var label: null
    property var sites: []
    signal opened(string target, string key)
    signal visited(string site)

    PanelSection { width: parent.width; visible: !!addresses.label; text: I18n.tr("Label", I18n.rev) }
    Button {
        id: imprint
        objectName: "detailsLabel"
        x: Metrics.gap4
        width: parent.width - Metrics.gap8
        visible: !!addresses.label
        enabled: visible && !!addresses.label.target
        padding: Metrics.gap6
        leftPadding: Metrics.gap8
        hoverEnabled: true
        implicitHeight: Math.max(logo.height, name.implicitHeight) + topPadding + bottomPadding
        Accessible.name: name.text
        Keys.onReturnPressed: clicked()
        Keys.onEnterPressed: clicked()
        onClicked: addresses.opened(addresses.label.target, addresses.label.key)
        HoverHandler { cursorShape: Qt.PointingHandCursor }
        background: Rectangle {
            radius: Metrics.radiusControl
            color: imprint.down ? Theme.color.stateSelected : imprint.enabled && imprint.hovered ? Theme.color.stateHover : "transparent"
            FocusRing { control: parent; visible: imprint.visualFocus }
        }
        contentItem: Item {
            LabelLogo {
                id: logo
                objectName: "detailsLabelLogo"
                anchors.verticalCenter: parent.verticalCenter
                width: Metrics.detailsLogo
                name: addresses.label ? addresses.label.name : ""
            }
            Text {
                id: name
                anchors.left: logo.right
                anchors.leftMargin: Metrics.gap10
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                text: addresses.label ? addresses.label.name : ""
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                font.pointSize: Type.body
                color: Theme.color.textPrimary
            }
        }
    }
    PanelSection { width: parent.width; visible: addresses.sites.length > 0; text: I18n.tr("External links", I18n.rev) }
    Row {
        x: Metrics.gap12
        topPadding: Metrics.gap2
        bottomPadding: Metrics.gap12
        spacing: Metrics.gap8
        Repeater {
            model: addresses.sites
            IconButton {
                required property var modelData
                objectName: "detailsSite"
                round: true
                tip: modelData.name
                Accessible.name: modelData.name
                Accessible.role: Accessible.Button
                onClicked: addresses.visited(modelData.name)
                SourceIcon {
                    anchors.centerIn: parent; width: Metrics.iconMd; height: width
                    monochrome: modelData.name === "Discogs"
                    sourceInfo: ({ icon: "qrc:/qt/qml/app/chilpa/kit/assets/icons/brands/" + ({ MusicBrainz: "musicbrainz", Discogs: "discogs", "Last.fm": "lastfm" })[modelData.name] + ".svg" })
                }
            }
        }
    }
}
