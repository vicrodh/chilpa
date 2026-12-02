import QtQuick
import QtQuick.Controls.Basic as Controls
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// The changes of a review, one line each and flat on the page: what happens
// and why, the music, where the file came from and its size. Removals read
// in the negative color. 200 per page. A narrow window folds the origin into
// the music column.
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
    readonly property real originWidth: narrow ? 0 : Math.min(DeviceLayout.originColumn, width / 4) // derived: a quarter at most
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
        Heading { width: table.actionWidth; leftPadding: Metrics.gap8; text: I18n.tr("Action", I18n.rev) }
        Heading { width: table.musicWidth; text: I18n.tr("Music", I18n.rev) }
        Heading { width: table.originWidth; visible: width > 0; text: I18n.tr("Origin", I18n.rev) }
        Heading { width: DeviceLayout.sizeWidth; rightPadding: Metrics.gap8; horizontalAlignment: Text.AlignRight; text: I18n.tr("Size", I18n.rev) }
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
        Controls.ScrollBar.vertical: ViewportScrollBar { gutter: Metrics.gap4 }
        delegate: Item {
            id: row
            required property var entry
            required property int index
            readonly property bool removal: (entry.approval || "") !== ""
            readonly property string actionText: [entry.action, entry.reason_label].filter(Boolean).join(" · ")
            readonly property string by: entry.playlist === true ? I18n.tr("Playlist", I18n.rev) : [entry.artist, entry.album].filter(Boolean).join(" · ")
            readonly property string byText: table.narrow ? [by, entry.origin_label].filter(Boolean).join(" · ") : by
            width: ListView.view.width
            height: DeviceLayout.lineHeight
            Accessible.role: Accessible.ListItem
            Accessible.name: [actionText, entry.title, by, entry.origin_label, entry.size].filter(Boolean).join(", ")
            ListRowSurface { anchors.fill: parent; rowIndex: row.index; hovered: hover.hovered }
            HoverHandler { id: hover }
            Text {
                objectName: "deviceChangeAction"
                x: Metrics.gap8
                width: Math.max(0, table.actionWidth - Metrics.gap8)
                anchors.verticalCenter: parent.verticalCenter
                text: row.actionText
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.pointSize: Type.row
                font.weight: row.removal ? Type.semibold : Type.regular
                color: row.removal ? Theme.color.statusNegative : Theme.color.textSecondary
            }
            Row {
                x: table.actionWidth
                width: table.musicWidth
                clip: true
                anchors.verticalCenter: parent.verticalCenter
                spacing: Metrics.gap8
                Text { id: title; width: Math.min(implicitWidth, parent.width); text: row.entry.title || ""; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.row; font.weight: Type.medium; color: Theme.color.textPrimary }
                Text { objectName: "deviceChangeBy"; width: Math.max(0, parent.width - title.width - parent.spacing); text: row.byText; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.row; color: Theme.color.textSecondary }
            }
            Text {
                objectName: "deviceChangeOrigin"
                x: table.actionWidth + table.musicWidth
                width: table.originWidth
                visible: width > 0
                anchors.verticalCenter: parent.verticalCenter
                text: row.entry.origin_label || ""
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.pointSize: Type.row
                color: Theme.color.textSecondary
            }
            Text {
                width: DeviceLayout.sizeWidth - Metrics.gap8
                anchors.right: parent.right
                anchors.rightMargin: Metrics.gap8
                anchors.verticalCenter: parent.verticalCenter
                horizontalAlignment: Text.AlignRight
                elide: Text.ElideLeft
                text: row.entry.size || ""
                font.pointSize: Type.row
                font.features: { "tnum": 1 }
                color: Theme.color.textSecondary
            }
        }
    }
    DevicePager { id: pager; anchors.right: parent.right; anchors.bottom: parent.bottom; controlPrefix: "device"; page: table.page; pages: table.pages; busy: table.busy; onPageAsked: page => table.pageAsked(page) }
    Text { anchors.centerIn: list; width: Math.max(0, list.width - Metrics.gap16); visible: table.rows.length === 0; text: table.emptyText; wrapMode: Text.WordWrap; horizontalAlignment: Text.AlignHCenter; font.pointSize: Type.body; color: Theme.color.textSecondary }
    CutTextTips { watching: list }
}
