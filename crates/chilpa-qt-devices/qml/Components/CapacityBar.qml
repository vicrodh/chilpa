import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// The storage by origin, drawn as one gauge: this Chilpa in the
// accent, what a reviewed sync adds outlined after it, another Chilpa's music
// in a lighter accent, the rest in grey, and the free space, marked in the
// positive color or, when a sync does not fit, in the negative one. `space`
// is the facade's `device_json().space`.
Column {
    id: capacity
    property var space: ({})
    property real adding: 0
    property string addingText
    property string freeText
    property bool low: false
    readonly property real total: space.capacity || 0
    readonly property bool known: total > 0
    readonly property string unknownText: I18n.tr("Capacity unknown", I18n.rev)
    readonly property string partialText: I18n.tr("At least these figures; the listing was cut short", I18n.rev)
    readonly property bool partial: space.complete === false
    // Each segment gets its share, cut to the width the earlier ones left.
    readonly property var widths: {
        let left = bar.width // derived: the track width still unclaimed
        const wanted = { "this": space["this"], adding: Math.min(adding, space.available || 0), other: space.other, foreign: space.foreign }
        const out = ({})
        for (const key of ["this", "adding", "other", "foreign"]) {
            out[key] = Math.min(left, share(wanted[key]))
            left -= out[key]
        }
        return out
    }
    readonly property var labels: space.labels || ({})
    readonly property var parts: [
        { key: "this", text: [labels["this"], space.this_text].filter(Boolean).join(" "), shown: true },
        { key: "adding", text: [I18n.tr("This sync", I18n.rev), addingText].filter(Boolean).join(" "), shown: adding > 0 },
        { key: "other", text: [labels.other, space.other_text].filter(Boolean).join(" "), shown: true },
        { key: "foreign", text: [labels.foreign, space.foreign_text].filter(Boolean).join(" "), shown: true }
    ]
    function share(bytes) { return known ? bar.width * Math.max(0, bytes || 0) / total : 0 } // derived: the bytes' fraction of the capacity
    spacing: Metrics.gap8

    Rectangle {
        id: bar
        objectName: "deviceCapacityBar"
        width: parent.width
        height: DeviceLayout.bar
        radius: Metrics.radiusArtSmall
        color: Theme.color.fillField
        clip: true
        Accessible.role: Accessible.Indicator
        Accessible.name: capacity.parts.filter(part => part.shown).map(part => part.text).concat([capacity.known ? "" : capacity.unknownText, capacity.partial ? capacity.partialText : "", capacity.freeText]).filter(Boolean).join(", ")
        Row {
            height: parent.height
            Rectangle { objectName: "deviceCapacityThis"; width: capacity.widths["this"]; height: parent.height; color: Theme.color.accent; topLeftRadius: bar.radius; bottomLeftRadius: bar.radius }
            Rectangle { objectName: "deviceCapacityAdding"; width: capacity.widths.adding; height: parent.height; color: "transparent"; border.width: Metrics.hairline; border.color: Theme.color.accent }
            Rectangle { objectName: "deviceCapacityOther"; width: capacity.widths.other; height: parent.height; color: Theme.color.accent; opacity: DeviceLayout.tintOpacity }
            Rectangle { objectName: "deviceCapacityForeign"; width: capacity.widths.foreign; height: parent.height; color: Theme.color.textTertiary }
        }
    }
    Flow {
        width: parent.width
        spacing: Metrics.gap16
        Repeater {
            model: capacity.parts
            Row {
                required property var modelData
                visible: modelData.shown
                spacing: Metrics.gap6
                Rectangle {
                    anchors.verticalCenter: parent.verticalCenter
                    width: DeviceLayout.swatch
                    height: DeviceLayout.swatch
                    radius: Metrics.hairline
                    color: modelData.key === "foreign" ? Theme.color.textTertiary : modelData.key === "adding" ? "transparent" : Theme.color.accent
                    opacity: modelData.key === "other" ? DeviceLayout.tintOpacity : 1
                    border.width: modelData.key === "adding" ? Metrics.hairline : 0
                    border.color: Theme.color.accent
                }
                Text { text: modelData.text; textFormat: Text.PlainText; font.pointSize: Type.small; color: Theme.color.textSecondary }
            }
        }
        Text { objectName: "deviceCapacityUnknown"; visible: !capacity.known; text: capacity.unknownText; textFormat: Text.PlainText; font.pointSize: Type.small; color: Theme.color.textSecondary }
        Text { objectName: "deviceCapacityPartial"; visible: capacity.partial; text: capacity.partialText; textFormat: Text.PlainText; font.pointSize: Type.small; color: Theme.color.textSecondary }
        Row {
            objectName: "deviceCapacityFree"
            spacing: Metrics.gap6
            Rectangle {
                objectName: "deviceCapacityFreeMark"
                visible: !capacity.low
                anchors.verticalCenter: parent.verticalCenter
                width: DeviceLayout.swatch
                height: DeviceLayout.swatch
                radius: width / 2 // derived: a dot
                color: Theme.color.statusPositive
            }
            Icon { objectName: "deviceCapacityLow"; visible: capacity.low; anchors.verticalCenter: parent.verticalCenter; glyph: Icons.alertTriangle; size: Metrics.iconSm; color: Theme.color.statusNegative }
            Text { text: capacity.freeText; textFormat: Text.PlainText; font.pointSize: Type.row; font.weight: Type.medium; color: Theme.color.textPrimary }
        }
    }
}
