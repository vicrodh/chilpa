import QtQuick
import QtQuick.Controls.Basic as Controls
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/FilterNames.js" as FilterNames

// At most thirteen column tags and one search tag; two visible lines at most.
Item {
    id: trail
    property var filters: ({})
    property string search: ""
    property var sourceNames: ({})
    // Room kept free before "Clear filters" for something placed there; Tracks keeps none.
    property int reserve: 0
    // Where that room ends, a gap before "Clear filters", on a whole pixel.
    readonly property int reserveEnd: Math.floor(clear.x) - Metrics.gap8
    // The right edge of the first line of tags, on a whole pixel: what sits beside it starts after.
    readonly property int firstLineEnd: {
        let end = 0
        for (const tag of flow.children)
            if (tag.visible && tag.width > 0 && tag.y < Metrics.hitMin)
                end = Math.max(end, tag.x + tag.width)
        return Math.ceil(end)
    }
    signal edited(string field, string label, Item anchor)
    signal removed(string field)
    signal cleared()
    // Named through FilterNames.js, with no names object of its own: on the first filter of a
    // session that object has answered undefined for its members, and the trail kept its room
    // with no tags.
    readonly property var entries: {
        const keys = ["title", "artist", "album", "source", "rating", "format", "quality", "bits", "rate", "favorite", "label", "year", "kind"]
        const result = keys.filter(key => {
            const value = filters[key]
            return typeof value === "boolean" || Array.isArray(value) && value.length > 0
        }).map(key => ({field:key, label:FilterNames.label(key, I18n), value:FilterNames.summary(key, filters[key], sourceNames, I18n),
            count:Array.isArray(filters[key]) ? filters[key].length : 0}))
        if (search) result.unshift({field:"search", label:FilterNames.label("search", I18n), value:search})
        return result
    }
    visible: entries.length > 0
    height: visible ? Math.max(Metrics.hitMin, tags.height) + Metrics.gap8 : 0
    Flickable {
        id: tags
        anchors.left: parent.left
        anchors.right: clear.left
        anchors.rightMargin: Metrics.gap8 + trail.reserve
        height: Math.min(flow.implicitHeight, Metrics.hitMin * 2 + Metrics.gap6) // derived: two tag lines
        contentWidth: width
        contentHeight: flow.implicitHeight
        boundsBehavior: Flickable.StopAtBounds
        clip: true
        Controls.ScrollBar.vertical: Controls.ScrollBar { policy: Controls.ScrollBar.AsNeeded }
        Flow {
            id: flow
            width: tags.width
            spacing: Metrics.gap6
            Repeater {
                model: trail.entries
                TrackFilterTag {
                    id: tag
                    required property var modelData
                    objectName: "tracksActive-" + modelData.field
                    label: modelData.label
                    value: modelData.value
                    count: modelData.count || 0
                    maximumWidth: Math.max(Metrics.hitMin, Math.min(Metrics.trackFilterTagWidth, tags.width))
                    onEdited: trail.edited(modelData.field, modelData.label, tag)
                    onRemoved: trail.removed(modelData.field)
                    onFocused: tags.contentY = Math.max(0, Math.min(y, tags.contentHeight - tags.height))
                }
            }
        }
    }
    CompactButton {
        id: clear
        objectName: "tracksClearFilters"
        anchors.right: parent.right
        width: Math.ceil(implicitWidth) // whole pixels, as the tags beside it
        text: I18n.tr("Clear filters", I18n.rev)
        quiet: true
        onClicked: trail.cleared()
    }
}
