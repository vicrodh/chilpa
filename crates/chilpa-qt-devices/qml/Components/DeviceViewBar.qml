import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives" as Kit
import "../Theme"

// The line over a list: its views in capitals and, to the right, what to show
// by origin, grid or list, a search and reading again. The tools go under the
// views when they do not fit beside them; a narrow window asks for the origin
// in a menu, keeps reading again beside grid or list and gives the search its
// own line.
Item {
    id: bar
    property var tabs: []
    property string tab
    property var filters: []
    property string filter
    property bool grid: true
    property string query
    property string placeholder
    property string reloadTip
    property bool narrow: false
    property bool busy: false
    property string prefix: "device"
    signal tabAsked(string value)
    signal filterAsked(string value)
    signal layoutAsked(bool grid)
    signal searchEdited(string text)
    signal reloadAsked()
    readonly property var chosenFilter: filters.find(option => option.value === filter) || ({ text: "" })
    readonly property real toolsNatural: (originBox.visible ? originBox.width + tools.spacing : 0) + (originButton.visible ? originButton.width + tools.spacing : 0)
        + layout.width + tools.spacing + DeviceLayout.searchWidth + (reload.visible ? reload.width + tools.spacing : 0) // derived: each tool's width plus the gap after it
    readonly property bool stacked: narrow || views.natural + toolsNatural + Metrics.gap20 > width // derived: the views, the tools and a gap must fit in one line
    onQueryChanged: if (search.text !== query) search.text = query
    implicitHeight: stacked ? tools.y + tools.height : Math.max(views.height, tools.height)

    SubTabs {
        id: views
        y: bar.stacked ? 0 : (tools.height - height) / 2 // derived: centered on the tools' line
        width: Math.min(natural, bar.width)
        options: bar.tabs
        current: bar.tab
        prefix: bar.prefix + "View"
        enabled: !bar.busy
        onActivated: value => bar.tabAsked(value)
    }
    Flow {
        id: tools
        x: bar.stacked ? 0 : bar.width - width
        y: bar.stacked ? views.height + Metrics.gap8 : 0
        width: bar.stacked ? bar.width : bar.toolsNatural
        spacing: Metrics.gap12
        Item {
            id: originBox
            visible: bar.filters.length > 0 && !bar.narrow
            width: Math.min(origins.natural, bar.width)
            height: Math.max(Metrics.fieldHeight, origins.height) // derived: a wrapped line makes the box taller than a field
            SubTabs { id: origins; width: parent.width; anchors.verticalCenter: parent.verticalCenter; small: true; options: bar.filters; current: bar.filter; prefix: bar.prefix + "Origin"; enabled: !bar.busy; onActivated: value => bar.filterAsked(value) }
        }
        PillButton {
            id: originButton
            objectName: bar.prefix + "OriginMenu"
            visible: bar.filters.length > 0 && bar.narrow
            kind: "ghost"
            glyph: Icons.chevronDown
            glyphAfter: true
            text: I18n.trArgs("Origin: {}", [bar.chosenFilter.text], I18n.rev)
            enabled: !bar.busy
            onClicked: originMenu.open()
            Menu {
                id: originMenu
                objectName: bar.prefix + "OriginChoices"
                y: originButton.height + Metrics.gap4
                entries: bar.filters.map(option => ({ text: option.text, checked: option.value === bar.filter }))
                onChosen: index => bar.filterAsked(bar.filters[index].value)
            }
        }
        Row {
            id: layout
            spacing: Metrics.gap2
            BarIconButton { objectName: bar.prefix + "Grid"; choice: true; enabled: !bar.busy; glyph: Icons.layoutGrid; tip: I18n.tr("Show as a grid", I18n.rev); checked: bar.grid; onClicked: if (!bar.grid) bar.layoutAsked(true) }
            BarIconButton { objectName: bar.prefix + "List"; choice: true; enabled: !bar.busy; glyph: Icons.layoutList; tip: I18n.tr("Show as a list", I18n.rev); checked: !bar.grid; onClicked: if (bar.grid) bar.layoutAsked(false) }
        }
        // One reload on screen: before the search on a narrow bar, after it otherwise.
        BarIconButton { objectName: bar.narrow ? bar.prefix + "Reload" : ""; visible: bar.narrow && bar.reloadTip !== ""; glyph: Icons.refresh; tip: bar.reloadTip; enabled: !bar.busy; onClicked: bar.reloadAsked() }
        Kit.SearchField {
            id: search
            Accessible.name: bar.placeholder
            objectName: bar.prefix + "Search"
            width: bar.narrow ? tools.width : DeviceLayout.searchWidth
            placeholder: bar.placeholder
            text: bar.query
            enabled: !bar.busy
            onTextChanged: if (text !== bar.query) bar.searchEdited(text)
        }
        BarIconButton { id: reload; objectName: bar.narrow ? "" : bar.prefix + "Reload"; visible: !bar.narrow && bar.reloadTip !== ""; glyph: Icons.refresh; tip: bar.reloadTip; enabled: !bar.busy; onClicked: bar.reloadAsked() }
    }
}
