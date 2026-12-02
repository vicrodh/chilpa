import QtQuick
import QtQuick.Controls.Basic as Controls
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// The changes of a review, flat on the page: what happens and why, the music,
// where the file came from and its size. Removals read in the negative color.
// 200 per page. A row is one line; when the columns do not fit (a narrow
// window, or an action and reason wider than their column) it takes two:
// the action, its reason and the size, then the music and its origin. The
// reason and the origin are measured and never elided; the title elides first.
Item {
    id: table
    property var rows: []
    property int page: 0
    property int pages: 1
    property bool busy: false
    property bool narrow: false
    property string emptyText: I18n.tr("No files need to change.", I18n.rev)
    signal pageAsked(int page)
    readonly property real actionWidth: Math.min(DeviceLayout.actionColumn, width / 2) // derived: never more than half of a very narrow table
    // Below this the columns cannot all fit and each row takes two lines.
    readonly property bool compact: narrow || width < DeviceLayout.actionColumn + DeviceLayout.originColumn + DeviceLayout.sizeWidth + DeviceLayout.originColumn // derived: the music column would be narrower than the origin column
    readonly property real originWidth: compact ? 0 : Math.min(DeviceLayout.originColumn, width / 4) // derived: a quarter at most
    readonly property real musicWidth: Math.max(0, width - actionWidth - originWidth - DeviceLayout.sizeWidth)
    onPageChanged: list.positionViewAtBeginning()

    component Heading: Text {
        height: DeviceLayout.tableHeader
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
        font.capitalization: Font.AllUppercase
        font.pointSize: Type.label
        font.weight: Type.semibold
        font.letterSpacing: Type.labelTracking
        color: Theme.color.textSecondary
    }
    Row {
        id: header
        visible: !table.compact
        Heading { width: table.actionWidth; leftPadding: Metrics.gap8; text: I18n.tr("Action", I18n.rev) }
        Heading { width: table.musicWidth; text: I18n.tr("Music", I18n.rev) }
        Heading { width: table.originWidth; visible: width > 0; text: I18n.tr("Origin", I18n.rev) }
        Heading { width: DeviceLayout.sizeWidth; rightPadding: Metrics.gap16; horizontalAlignment: Text.AlignRight; text: I18n.tr("Size", I18n.rev) }
    }
    Rectangle { y: header.height; width: parent.width; height: Metrics.hairline; color: Theme.color.strokeHairline }
    KeyedModel { id: changes; keyField: "path"; items: table.rows }
    ListView {
        id: list
        objectName: "deviceChangeList"
        y: header.height + Metrics.hairline
        width: parent.width
        height: Math.max(0, pager.y - y - Metrics.gap4)
        clip: true
        model: changes
        reuseItems: true
        cacheBuffer: DeviceLayout.lineHeight * 4 // derived: four rows of runway
        boundsBehavior: Flickable.StopAtBounds
        Controls.ScrollBar.vertical: ViewportScrollBar {}
        delegate: Item {
            id: row
            required property var entry
            required property int index
            readonly property bool removal: (entry.approval || "") !== ""
            readonly property string reason: entry.reason_label || ""
            readonly property string actionText: [entry.action, reason].filter(Boolean).join(" · ")
            readonly property string by: entry.playlist === true ? I18n.tr("Playlist", I18n.rev) : [entry.artist, entry.album].filter(Boolean).join(" · ")
            readonly property string group: ({ managed: I18n.tr("Managed file", I18n.rev), other: I18n.tr("File from another Chilpa", I18n.rev), foreign: I18n.tr("File not from Chilpa", I18n.rev) })[entry.approval || ""] || ""
            readonly property real actionImplicit: actionLabel.implicitWidth + (reason !== "" ? separator.implicitWidth + reasonLabel.implicitWidth : 0)
            readonly property bool stacked: table.compact || actionImplicit > table.actionWidth - Metrics.gap8
            readonly property real actionRoom: stacked ? width - DeviceLayout.sizeWidth - Metrics.gap16 : table.actionWidth - Metrics.gap8 // derived: the first line up to the size
            readonly property real lineOne: stacked ? height / 4 : height / 2 // derived: centre of the first line of two
            readonly property real lineTwo: height * 3 / 4 // derived: centre of the second line of two
            width: ListView.view.width
            height: stacked ? DeviceLayout.stackedLineHeight : DeviceLayout.lineHeight
            Accessible.role: Accessible.ListItem
            Accessible.name: [actionText, entry.title, by, entry.origin_label, group, entry.size].filter(Boolean).join(", ")
            ListRowSurface { anchors.fill: parent; rowIndex: row.index; hovered: hover.hovered }
            HoverHandler { id: hover }
            Row {
                x: Metrics.gap8
                y: row.lineOne - height / 2
                Text {
                    id: actionLabel
                    objectName: "deviceChangeAction"
                    width: Math.min(implicitWidth, Math.max(0, row.actionRoom - (row.reason !== "" ? separator.implicitWidth + reasonLabel.width : 0)))
                    text: row.entry.action || ""
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    font.pointSize: Type.row
                    font.weight: row.removal ? Type.semibold : Type.regular
                    color: row.removal ? Theme.color.statusNegative : Theme.color.textSecondary
                }
                Text { id: separator; visible: row.reason !== ""; text: " · "; textFormat: Text.PlainText; font.pointSize: Type.row; color: actionLabel.color }
                Text {
                    id: reasonLabel
                    objectName: "deviceChangeReason"
                    visible: row.reason !== ""
                    width: Math.min(implicitWidth, Math.max(0, row.actionRoom - separator.implicitWidth))
                    text: row.reason
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    font.pointSize: Type.row
                    font.weight: actionLabel.font.weight
                    color: actionLabel.color
                }
            }
            Row {
                x: row.stacked ? Metrics.gap8 : table.actionWidth
                y: (row.stacked ? row.lineTwo : row.height / 2) - height / 2
                width: row.stacked ? Math.max(0, row.width - Metrics.gap8 - Metrics.gap16 - origin.width - (origin.width > 0 ? Metrics.gap8 : 0)) : table.musicWidth
                clip: true
                spacing: Metrics.gap8
                Text {
                    id: title
                    width: Math.min(implicitWidth, row.stacked ? Math.max(parent.width * 3 / 5, parent.width - byLabel.implicitWidth - parent.spacing) : parent.width) // derived: a title leaves the artist at least two fifths when it is long
                    text: row.entry.title || ""; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.row; font.weight: Type.medium; color: Theme.color.textPrimary
                }
                Text { id: byLabel; objectName: "deviceChangeBy"; width: Math.max(0, Math.min(implicitWidth, parent.width - title.width - parent.spacing)); text: row.by; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.row; color: Theme.color.textSecondary }
            }
            TextMetrics { id: originMetrics; font: origin.font; text: origin.text }
            Text {
                id: origin
                objectName: "deviceChangeOrigin"
                x: row.stacked ? row.width - Metrics.gap16 - width : table.actionWidth + table.musicWidth
                y: (row.stacked ? row.lineTwo : row.height / 2) - height / 2
                width: row.stacked ? Math.min(Math.ceil(originMetrics.advanceWidth) + 1, row.width / 2) : table.originWidth // derived: its measured width plus a pixel of rounding, half of a narrow row at most
                visible: width > 0
                text: row.entry.origin_label || ""
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.pointSize: Type.row
                color: Theme.color.textSecondary
            }
            Text {
                width: DeviceLayout.sizeWidth - Metrics.gap16
                x: row.width - Metrics.gap16 - width
                y: row.lineOne - height / 2
                horizontalAlignment: Text.AlignRight
                elide: Text.ElideRight
                text: row.entry.size || ""
                font.pointSize: Type.row
                font.features: { "tnum": 1 }
                color: Theme.color.textSecondary
            }
        }
    }
    DevicePager { id: pager; anchors.right: parent.right; anchors.rightMargin: Metrics.gap8; anchors.bottom: parent.bottom; controlPrefix: "device"; page: table.page; pages: table.pages; busy: table.busy; onPageAsked: page => table.pageAsked(page) }
    Text { anchors.centerIn: list; width: Math.max(0, list.width - Metrics.gap16); visible: table.rows.length === 0; text: table.emptyText; wrapMode: Text.WordWrap; horizontalAlignment: Text.AlignHCenter; font.pointSize: Type.body; color: Theme.color.textSecondary }
    CutTextTips { watching: list }
}
