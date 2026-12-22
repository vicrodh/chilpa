import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// One entry in a sidebar list for artists, composers or labels, with an optional
// alphabetical heading above the first row of each letter group.
Item {
    id: row
    property string heading: ""
    property string name: ""
    property string detail: ""
    property string kind: "label"
    property url portrait: ""
    property bool selected: false
    // The keyboard is on this row of its list.
    property bool focused: false
    property bool activeImages: true
    signal activated()

    readonly property bool hasHeading: heading !== ""
    readonly property bool circular: kind === "artist" || kind === "composer"
    function initials() { return (name || "").split(/\s+/).filter(Boolean).slice(0, 2).map(word => word[0]).join("").toUpperCase() }

    Accessible.role: Accessible.ListItem
    Accessible.name: name
    Accessible.description: detail
    Accessible.selectable: true
    Accessible.selected: selected
    Accessible.onPressAction: activated()
    implicitHeight: (hasHeading ? Metrics.scenePanelGroupHeader : 0) + Metrics.scenePanelRow

    Text {
        visible: row.hasHeading
        x: Metrics.gap8
        y: Metrics.scenePanelGroupHeader - implicitHeight - Metrics.gap4
        text: row.heading
        textFormat: Text.PlainText
        font.pointSize: Type.label
        font.weight: Type.semibold
        color: Theme.color.textTertiary
    }

    Rectangle {
        id: surface
        x: 0
        y: row.hasHeading ? Metrics.scenePanelGroupHeader : 0
        width: parent.width
        height: Metrics.scenePanelRow
        radius: Metrics.radiusControl
        color: row.selected ? Theme.color.rowSelected : hover.hovered ? Theme.color.stateHover : "transparent"

        Loader {
            id: badge
            x: Metrics.gap8
            anchors.verticalCenter: parent.verticalCenter
            width: Metrics.scenePanelPortrait
            height: width
            sourceComponent: row.circular ? personAvatar : labelBadge
        }

        Component {
            id: personAvatar
            ArtistPortrait {
                id: avatar
                radius: width * Metrics.sceneCircleRadius
                chosen: row.portrait
                name: row.name
                activeImages: row.activeImages
                Text {
                    anchors.centerIn: parent
                    visible: !avatar.ready
                    text: row.initials()
                    textFormat: Text.PlainText
                    font.pointSize: Type.label
                    font.weight: Type.semibold
                    color: Theme.color.textSecondary
                }
            }
        }

        Component {
            id: labelBadge
            Rectangle {
                radius: Metrics.radiusControl
                color: Theme.color.surfaceRaised
                Edge {}
                Icon {
                    anchors.centerIn: parent
                    glyph: Icons.building
                    size: Metrics.iconSm
                    color: Theme.color.accent
                }
            }
        }

        Column {
            anchors.left: badge.right
            anchors.leftMargin: Metrics.gap12
            anchors.right: parent.right
            anchors.rightMargin: Metrics.gap8
            anchors.verticalCenter: parent.verticalCenter
            spacing: Metrics.gap2
            Text {
                width: parent.width
                text: row.name
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.pointSize: Type.body
                font.weight: row.selected ? Type.semibold : Type.regular
                color: Theme.color.textPrimary
            }
            Text {
                width: parent.width
                visible: row.detail !== ""
                text: row.detail
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.pointSize: Type.meta
                color: Theme.color.textSecondary
            }
        }

        FocusRing { visible: row.focused }
        HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
        TapHandler { onTapped: row.activated() }
    }
}
