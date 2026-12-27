import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Theme/MixtapeItems.js" as MixtapeItems

// What a collection's page is looked at with: its random mix, the order, the
// filter, choosing items, the view and the search, which takes a line of its
// own where there is no room beside them.
Item {
    id: tools
    property var items: []
    property MixtapeLook look: null
    // Of what the look filters by, what there still is.
    property var kinds: []
    property var sources: []
    property bool selecting: false
    readonly property alias typed: find.typed
    readonly property int filters: kinds.length + sources.length
    readonly property var views: ["list", "grid", "expanded"]
    signal mixAsked()
    signal selectToggle()
    function clear() { find.clear() }
    // What the buttons take on one line: a Flow tells the width it was given.
    readonly property real wanted: buttons.children.reduce((sum, one) => sum + one.width + buttons.spacing, -buttons.spacing)
    readonly property bool beside: wanted + Metrics.gap16 + find.width <= width
    implicitHeight: beside ? Math.max(buttons.height, find.height) : buttons.height + Metrics.gap8 + find.height

    Flow {
        id: buttons
        width: Math.min(tools.wanted, tools.width)
        spacing: Metrics.gap8
        PillButton { objectName: "mixtapeMix"; glyph: Lucide.dices; iconFamily: Lucide.font; text: I18n.tr("DJ mix", I18n.rev); onClicked: tools.mixAsked() }
        SortButton {
            objectName: "mixtapeSort"
            value: tools.look?.order || "custom"
            options: [
                { value: "custom", text: I18n.tr("Custom", I18n.rev), fixed: true },
                { value: "name", text: I18n.tr("Name", I18n.rev) },
                { value: "year", text: I18n.tr("Year", I18n.rev), descending: true },
                { value: "tracks", text: I18n.tr("Tracks", I18n.rev), descending: true }
            ]
            onPicked: value => tools.look.set({ order: value })
        }
        PillButton {
            id: filter
            objectName: "mixtapeFilter"
            glyph: Icons.filter
            text: tools.filters === 0 ? I18n.tr("Filter", I18n.rev) : I18n.trCount("{} filter", "{} filters", tools.filters, I18n.rev)
            kind: tools.filters > 0 ? "primary" : "secondary"
            onClicked: choices.open()
            Menu {
                id: choices
                objectName: "mixtapeFilters"
                y: filter.height + Metrics.gap4
                // It stays open: several are chosen in one go.
                entries: [{ text: I18n.tr("Type", I18n.rev), note: true }].concat(MixtapeItems.kinds(tools.items).map(kind => (
                    { text: tools.kindName(kind), kinds: kind, checked: tools.kinds.includes(kind), keepOpen: true })),
                    [{ separator: true }, { text: I18n.tr("Source", I18n.rev), note: true }], MixtapeItems.sources(tools.items).map(source => (
                    { text: source.name, sources: source.id, sourceInfo: MixtapeItems.badge(source), checked: tools.sources.includes(source.id), keepOpen: true })),
                    [{ separator: true }, { text: I18n.tr("Clear filters", I18n.rev), clear: true, enabled: tools.filters > 0 }])
                onChosen: index => {
                    const entry = entries[index], turned = (those, one) => those.includes(one) ? those.filter(other => other !== one) : those.concat([one])
                    if (entry.clear) tools.look.set({ kinds: [], sources: [] })
                    else tools.look.set({ kinds: entry.kinds ? turned(tools.kinds, entry.kinds) : tools.kinds, sources: entry.sources ? turned(tools.sources, entry.sources) : tools.sources })
                }
            }
        }
        IconButton {
            objectName: "mixtapeSelect"
            size: Metrics.pillHeight
            glyph: Icons.checkbox
            checked: tools.selecting
            tip: tools.selecting ? I18n.tr("Finish selecting", I18n.rev) : I18n.tr("Select items", I18n.rev)
            onClicked: tools.selectToggle()
        }
        SegmentedControl {
            objectName: "mixtapeView"
            options: [
                { glyph: Icons.list, tip: I18n.tr("List", I18n.rev) },
                { glyph: Icons.layoutGrid, tip: I18n.tr("Grid", I18n.rev) },
                { glyph: Icons.listDetails, tip: I18n.tr("Expandable list", I18n.rev) }
            ]
            current: tools.views.indexOf(tools.look?.view || "list")
            onActivated: index => tools.look.set({ view: tools.views[index] })
        }
    }
    SettledSearchField {
        id: find
        objectName: "mixtapeSearch"
        anchors.right: parent.right
        y: tools.beside ? (buttons.height - height) / 2 : buttons.height + Metrics.gap8
        width: Math.min(Metrics.screenSearch, tools.width)
    }

    function kindName(kind) {
        return kind === "album" ? I18n.tr("Album", I18n.rev) : kind === "track" ? I18n.tr("Track", I18n.rev)
            : kind === "playlist" ? I18n.tr("Playlist", I18n.rev) : I18n.tr("Smart playlist", I18n.rev)
    }
}
