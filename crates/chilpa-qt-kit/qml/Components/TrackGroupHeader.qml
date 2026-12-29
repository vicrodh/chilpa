import QtQuick
import "../Theme"
import "../Primitives"

// What stands before a group of rows in a track list (design/03 TrackRow).
// As a divider: the group's own cover when it has one, a disc when it has
// not, its label and how many follow. As a record among several, or one
// disc of a box: its cover, its title, whose it is and a line about it.
Item {
    id: head

    // The row of a track list it is the header of, which it reads itself
    // from; or nothing, and each part is given.
    property var of: null
    property string glyph: of && of.headerGlyph ? of.headerGlyph : Icons.disc
    property string iconFamily: of && of.headerIconFamily ? of.headerIconFamily : ""
    property bool record: of ? of.record : false
    property bool work: of ? of.headerWork : false
    property int depth: of && of.headerDepth !== undefined ? of.headerDepth : 0
    property string label: of ? of.headerLabel : ""
    property string composer: of ? of.headerComposer : ""
    property string composerTarget: of ? of.headerComposerTarget : ""
    property string artist: of ? of.artist : ""
    property string meta: of ? of.headerMeta : ""
    property url art: of ? of.art : ""
    property bool discActions: false
    property int actionHovered: 0
    // Colors the cover's place while it has none.
    property int tint: of ? of.index : 0

    // The line that closes the work above, and nothing else.
    property bool rule: of ? of.headerRule === true : false
    // What it offers, as the list's pointer names it: 1 plays, 2 shuffles, 3 queues.
    readonly property var actions: work || record ? [1, 3] : [1, 2, 3]
    readonly property int actionSize: work || record ? Metrics.button24 : Metrics.button30
    readonly property real actionsWidth: discActions ? discButtons.width + Metrics.gap12 + Metrics.gap10 : 0 // derived: the buttons, a gap before them and the edge after

    readonly property bool covered: art.toString() !== ""
    readonly property bool sectionWork: work && !record && depth > 0
    readonly property Item composerLabel: composerName
    readonly property Item actionArea: discButtons

    implicitHeight: rule ? Metrics.rowRule : record ? Metrics.rowRecord : sectionWork ? Metrics.rowGroup : work ? Metrics.rowWork : Metrics.rowGroup

    Rectangle {
        objectName: "workEnd"
        visible: head.rule
        x: Metrics.gap12
        width: head.width - Metrics.gap12 - Metrics.gap10
        anchors.verticalCenter: parent.verticalCenter
        height: Metrics.hairline
        color: Theme.color.strokeHairline
    }

    Row {
        visible: !head.record && !head.work && !head.rule
        width: parent.width - (head.discActions ? discButtons.width + Metrics.gap12 : 0)
        anchors.verticalCenter: parent.verticalCenter
        spacing: Metrics.gap8

        Loader {
            active: !head.record && head.covered
            visible: active
            anchors.verticalCenter: parent.verticalCenter
            sourceComponent: ArtTile {
                width: Metrics.artGroup
                height: Metrics.artGroup
                radius: Metrics.radiusArtSmall
                source: head.art
                tint: head.tint
            }
        }
        Icon {
            visible: !head.covered
            anchors.verticalCenter: parent.verticalCenter
            glyph: head.glyph
            iconFamily: head.iconFamily
            size: Metrics.iconMd
            color: Theme.color.accent
        }
        Text {
            anchors.verticalCenter: parent.verticalCenter
            width: Math.min(implicitWidth, Math.max(0, parent.width - Metrics.artGroup - metaText.implicitWidth - Metrics.gap24))
            text: head.label
            elide: Text.ElideRight
            font.pointSize: Type.meta
            font.weight: Type.semibold
            color: Theme.color.textPrimary
        }
        Text {
            id: metaText
            anchors.verticalCenter: parent.verticalCenter
            text: head.meta
            font.pointSize: Type.meta
            color: Theme.color.textTertiary
        }
    }

    TrackGroupButtons {
        id: discButtons
        visible: head.discActions
        actions: head.actions
        size: head.actionSize
        hovered: head.actionHovered
        x: head.width - width - Metrics.gap10
        // A work's stand on the line of its title.
        y: head.work && !head.record ? workRow.y + (workTitle.height - height) / 2 : (head.height - height) / 2
    }

    Text {
        id: workLength
        objectName: "workLength"
        visible: head.work && !head.record && text !== ""
        x: head.width - width - (head.discActions ? head.actionsWidth : Metrics.gap10)
        y: workRow.y + (workTitle.height - height) / 2
        text: head.meta
        font.pointSize: Type.meta
        color: Theme.color.textTertiary
    }

    Row {
        id: workRow
        visible: head.work && !head.record
        x: head.sectionWork ? Metrics.gap24 : Metrics.gap12
        y: head.sectionWork ? Metrics.gap6 : Metrics.gap14
        width: (workLength.visible ? workLength.x - Metrics.gap12 : head.width - head.actionsWidth) - x
        height: (head.sectionWork ? Metrics.rowGroup - Metrics.gap6 : Metrics.rowWork - Metrics.gap14) - Metrics.gap4
        spacing: 0
        Text {
            id: workTitle
            objectName: "workHeaderTitle"
            width: Math.min(implicitWidth, Math.max(0, parent.width - (!head.sectionWork && head.composer !== "" ? prefix.implicitWidth + composerName.implicitWidth + suffix.implicitWidth : 0)))
            text: head.label
            elide: Text.ElideRight
            font.pointSize: head.sectionWork ? Type.meta : Type.body
            font.weight: head.sectionWork ? Type.semibold : Type.bold
            color: head.sectionWork ? Theme.color.textSecondary : Theme.color.textPrimary
        }
        Text {
            id: prefix
            visible: !head.sectionWork && head.composer !== ""
            text: "("
            leftPadding: Metrics.gap4
            font.pointSize: Type.body
            font.weight: Type.bold
            color: Theme.color.textSecondary
        }
        Text {
            id: composerName
            visible: !head.sectionWork && head.composer !== ""
            text: head.composer
            font.pointSize: Type.body
            font.weight: Type.bold
            color: head.composerTarget !== "" ? Theme.color.accent : Theme.color.textSecondary
        }
        Text {
            id: suffix
            visible: !head.sectionWork && head.composer !== ""
            text: ")"
            font.pointSize: Type.body
            font.weight: Type.bold
            color: Theme.color.textSecondary
        }
    }

    Row {
        visible: head.record
        width: parent.width - head.actionsWidth
        anchors.verticalCenter: parent.verticalCenter
        spacing: Metrics.gap12

        Loader {
            id: cover
            active: head.record
            visible: active
            width: Metrics.artRecord
            height: Metrics.artRecord
            sourceComponent: ArtTile {
                radius: Metrics.radiusArtSmall
                source: head.art
                tint: head.tint
            }
        }
        Column {
            width: parent.width - cover.width - parent.spacing
            anchors.verticalCenter: parent.verticalCenter
            spacing: Metrics.gap2

            Text {
                width: parent.width
                text: head.label
                elide: Text.ElideRight
                font.pointSize: Type.body
                font.weight: Type.semibold
                color: Theme.color.textPrimary
            }
            Text {
                width: parent.width
                visible: text !== ""
                text: head.artist
                elide: Text.ElideRight
                font.pointSize: Type.meta
                color: Theme.color.textSecondary
            }
            Text {
                width: parent.width
                visible: text !== ""
                text: head.meta
                elide: Text.ElideRight
                font.pointSize: Type.meta
                color: Theme.color.textTertiary
            }
        }
    }
}
