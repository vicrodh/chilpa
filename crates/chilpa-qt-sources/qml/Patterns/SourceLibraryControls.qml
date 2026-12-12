import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

Row {
    id: controls
    required property string source
    property string entity: "album"
    property bool allowGrouping: true
    // The orders and groupings the shelf's records differ by, as the facade
    // says ({orders, groups}). Until it says, the order and grouping kept
    // for this shelf stand as they are, and the menus hold only them beside
    // Default and Alphabetical: nothing of another shelf, nothing that may
    // do nothing. The buttons narrow their own menus while waiting: `orders`
    // must not read the kept order, or making the page loops on it.
    property var choices: ({})
    // The listing shown. Choices that name another (a track list moving
    // between listings keeps its last) are not known here.
    property string listing: ""
    readonly property bool known: !!choices && Array.isArray(choices.orders) && Array.isArray(choices.groups) && (choices.listing === undefined || choices.listing === listing)
    readonly property string prefix: "ui.source." + source + "."
    property string order: SettingsModel.kept(prefix + "order") || "default"
    property string grouping: SettingsModel.kept(prefix + "group")
    property bool descending: SettingsModel.kept(prefix + "descending") === "true"
    // Once known, an order or a grouping kept from when the shelf offered it reads as Default, in its own direction, or as none.
    readonly property bool offered: orders.some(o => o.value === order)
    readonly property string sort: offered ? order + (descending ? ":desc" : ":asc") : "default:asc"
    readonly property string grouped: groups.some(o => o.value === grouping) ? grouping : ""
    spacing: Metrics.gap8
    readonly property var orders: {
        const result = [{value: "default", text: I18n.tr("Default", I18n.rev)}, {value: "added", text: I18n.tr("Date added", I18n.rev)}, {value: "title", text: I18n.tr("Alphabetical", I18n.rev)}]
        if (entity === "playlist") result.push({value: "updated", text: I18n.tr("Date updated", I18n.rev)}, {value: "track-count", text: I18n.tr("Track count", I18n.rev)})
        if (entity === "track") result.push({value: "release", text: I18n.tr("Release", I18n.rev)})
        if (entity === "album" || entity === "track") result.push({value: "artist", text: I18n.tr("Artist", I18n.rev)}, {value: "label", text: I18n.tr("Label", I18n.rev)}, {value: "genre", text: I18n.tr("Genre", I18n.rev)}, {value: "release-date", text: I18n.tr("Release date", I18n.rev)})
        if (entity !== "artist") result.push({value: "duration", text: I18n.tr("Duration", I18n.rev)})
        return known ? result.filter(o => choices.orders.includes(o.value)) : result
    }
    readonly property var groups: {
        const result = [{value: "", text: I18n.tr("No grouping", I18n.rev)}]
        if (entity === "track") result.push({value: "album", text: I18n.tr("By album", I18n.rev)}, {value: "artist", text: I18n.tr("By artist", I18n.rev)}, {value: "name", text: I18n.tr("By letter", I18n.rev)})
        if (entity === "album" || entity === "artist") result.push({value: "letter", text: I18n.tr("By letter", I18n.rev)})
        if (entity === "album") result.push({value: "artist", text: I18n.tr("By artist", I18n.rev)}, {value: "year", text: I18n.tr("By year", I18n.rev)}, {value: "decade", text: I18n.tr("By decade", I18n.rev)})
        return known ? result.filter(o => o.value === "" || choices.groups.includes(o.value)) : result
    }
    onPrefixChanged: {
        order = SettingsModel.kept(prefix + "order") || "default"
        grouping = SettingsModel.kept(prefix + "group")
        descending = SettingsModel.kept(prefix + "descending") === "true"
    }
    SortButton {
        objectName: "sourceOrder"
        value: controls.offered ? controls.order + (controls.descending ? "-desc" : "") : "default"
        options: controls.known ? controls.orders : controls.orders.filter(o => ["default", "title", controls.order].includes(o.value))
        onPicked: value => {
            controls.order = baseOf(value)
            controls.descending = value !== controls.order
            SettingsModel.keep(controls.prefix + "order", controls.order)
            SettingsModel.keep(controls.prefix + "descending", String(controls.descending))
        }
    }
    // Until the shelf's groupings are known the button keeps its place.
    SortButton { objectName: "sourceGrouping"; visible: controls.allowGrouping && controls.groups.length > 1; directed: false; glyph: Icons.stack2; value: controls.grouped; options: controls.known ? controls.groups : controls.groups.filter(o => o.value === "" || o.value === controls.grouping); onPicked: value => { controls.grouping = value; SettingsModel.keep(controls.prefix + "group", value) } }
}
