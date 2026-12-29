import QtQuick
import app.chilpa.kit
import "../Theme"

// The header's content stays behind the list's one pointer. Its actions
// are drawn here and that pointer resolves their clicks: a button with a
// pointer of its own would take the hover away from the list.
Item {
    id: header
    required property var row
    property bool actionsEnabled: false
    readonly property Item composerLabel: content.item ? content.item.composerLabel : null
    readonly property Item actionArea: content.item && content.item.discActions ? content.item.actionArea : null

    function actionAt(from, x, y) {
        const buttons = actionArea
        if (!buttons || !buttons.visible) return 0
        const point = buttons.mapFromItem(from, x, y)
        if (point.y < 0 || point.y >= buttons.height) return 0
        const size = content.item.actionSize, step = size + Metrics.gap4
        const index = Math.floor(point.x / step)
        const shown = content.item.actions
        return index >= 0 && index < shown.length && point.x - index * step < size ? shown[index] : 0
    }

    x: row.cols.indexX
    width: row.width - x
    height: row.height
    Loader {
        id: content
        anchors.fill: parent
        active: header.row.header
        sourceComponent: TrackGroupHeader {
            objectName: "groupHeader"
            of: header.row
            composer: Prefs.trackComposers ? header.row.headerComposer : ""
            discActions: header.actionsEnabled && header.row.headerRule !== true
            actionHovered: header.row.actionHovered
        }
    }
}
