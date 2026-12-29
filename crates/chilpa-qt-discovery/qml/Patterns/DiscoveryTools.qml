import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Components"
import "qrc:/qt/qml/app/chilpa/blacklist/qml/Components"

ScreenHead {
    id: tools
    objectName: "discoveryTools"
    property alias text: find.text
    property string mode: "genres"
    // The order chosen here; none leaves it to what the list is gathered under.
    property string order: ""
    property string scope: "all"
    property bool listing: true
    property bool recording: false
    property bool tracks: false
    // A tab that is read whole: nothing here searches or orders it.
    property bool repertoire: false
    property bool overview: false
    property bool work: false
    property bool detail: false
    property var sources: []
    property var excludedSources: []
    // What compositions can be narrowed by, and the periods and forms chosen.
    property var filters: ({})
    property var periods: []
    property var forms: []
    // Composers, compositions and performers of the classical tradition only,
    // as Roon opens them; the other choice shows every one.
    property bool classical: true
    property bool composer: false
    // A genre's own page: its route key, for its More; empty elsewhere.
    property string genreKey: ""
    property string viewMode: "grid"
    readonly property bool supportsSidebarView: !detail && listing && (mode === "labels" || mode === "composers")
    // A list of who plays, conducts or sings.
    readonly property bool performers: mode === "conductors" || mode === "ensembles" || mode === "soloists"
    readonly property bool classicalChoice: (mode === "compositions" || mode === "composers" || mode === "conductors" || mode === "ensembles") && listing && !detail
    // A list of compositions: all of them, or a person's.
    readonly property bool compositions: listing && !work && !recording && (mode === "compositions" || detail && (mode === "composers" || performers))
    // What compositions are gathered under, kept from one visit to the next.
    readonly property string groupPreference: "ui.compositions.group"
    property string group: SettingsModel.kept(groupPreference) || ""
    readonly property var groups: [{value:"",text:I18n.tr("No grouping", I18n.rev)}]
        .concat(composer ? [] : [{value:"composer",text:I18n.tr("Composer", I18n.rev)}], [{value:"album",text:I18n.tr("Album", I18n.rev)}, {value:"form",text:I18n.tr("Form", I18n.rev)}])
    readonly property string grouping: compositions && groups.some(choice => choice.value === group) ? group : ""
    readonly property var orders: (grouping === "album" ? [{value:"album",text:I18n.tr("Album order", I18n.rev),fixed:true}] : []).concat([{value:"name",text:I18n.tr("Name", I18n.rev)}],
        compositions ? (composer ? [] : [{value:"composer",text:I18n.tr("Composer", I18n.rev)}]).concat([{value:"catalogue",text:I18n.tr("Catalog number", I18n.rev)}, {value:"recordings",text:I18n.tr("Recordings", I18n.rev),descending:true}])
        : (mode === "labels" || mode === "composers" || performers) && listing && !detail ? [{value:"albums",text:I18n.tr("Most albums", I18n.rev),fixed:true}] : [])
    // Under an album works go as it plays them; under a composer or a form, and on a composer's own page, by catalogue number.
    readonly property string ownOrder: grouping === "album" ? "album" : compositions && (composer || grouping !== "") ? "catalogue" : "name"
    // The order in use: one chosen on another tab or grouping may not exist on this one.
    readonly property string sorting: orders.some(choice => choice.value === order.replace(/-(asc|desc)$/, "")) ? order : ownOrder
    // What was chosen when the page was left.
    function recall(state) {
        text = state.text || ""; order = state.order || ""; scope = state.scope || "all"
        periods = state.periods || []; forms = state.forms || []
    }
    readonly property bool narrowed: workFilters.visible && workFilters.narrowed
    // What an empty listing says, for the search, the switch and the mode.
    readonly property string emptyText: narrowed ? I18n.tr("No results found", I18n.rev) : text !== "" ? I18n.tr("No matches. Try another search.", I18n.rev)
        : mode === "genres" ? I18n.tr("No genres with albums in this selection", I18n.rev)
        : mode === "labels" ? I18n.tr("No labels with albums in this selection", I18n.rev)
        : classicalChoice && classical && performers ? I18n.tr("Nobody is credited on a classical work here yet. Choose All to see every credit.", I18n.rev)
        : mode === "soloists" && !detail ? I18n.tr("No soloist credits yet.", I18n.rev)
        : mode === "conductors" && !detail ? I18n.tr("No conductor credits yet.", I18n.rev)
        : mode === "ensembles" && !detail ? I18n.tr("No orchestra or ensemble credits yet.", I18n.rev)
        : classicalChoice && classical ? (mode === "composers" ? I18n.tr("No classical composers yet. Choose All composers to see every composer credit.", I18n.rev)
            : I18n.tr("No classical compositions yet. Choose All compositions to see every work.", I18n.rev))
        : mode === "composers" && !composer ? I18n.tr("No composer credits yet. Add composers in the metadata editor.", I18n.rev)
        : I18n.tr("No work tags in this selection. Composer credits are still available under Albums and Tracks.", I18n.rev)
    signal sourcesChosen(var excluded)
    signal queryChanged()
    signal customizeRequested()
    signal viewModeChosen(string next)
    flexible: find
    SearchField {
        id: find
        objectName: "discoverySearch"
        maximumLength: Metrics.discoverySearchChars
        anchors.verticalCenter: parent.verticalCenter
        width: Math.max(0, Math.min(Metrics.screenSearch, tools.flexibleRoom))
        visible: !tools.recording && !tools.tracks && !tools.repertoire
        placeholder: tools.work ? I18n.tr("Filter recordings", I18n.rev) : I18n.tr("Search your library", I18n.rev)
        onTextChanged: tools.queryChanged()
        onEscaped: text = ""
    }
    SegmentedControl {
        objectName: "discoveryClassical"
        anchors.verticalCenter: parent.verticalCenter
        visible: tools.classicalChoice
        options: [{text:I18n.tr("Classical", I18n.rev)}, {text:tools.performers ? I18n.tr("All", I18n.rev) : tools.mode === "composers" ? I18n.tr("All composers", I18n.rev) : I18n.tr("All compositions", I18n.rev)}]
        current: tools.classical ? 0 : 1
        onActivated: index => { tools.classical = index === 0; tools.queryChanged() }
    }
    SortButton {
        objectName: "discoverySort"
        anchors.verticalCenter: parent.verticalCenter
        visible: find.visible
        value: tools.sorting
        options: tools.orders
        onPicked: value => { tools.order = value; tools.queryChanged() }
    }
    SortButton {
        objectName: "discoveryGroup"
        anchors.verticalCenter: parent.verticalCenter
        visible: tools.compositions
        directed: false; glyph: Icons.stack2; value: tools.grouping
        options: tools.groups
        onPicked: value => { tools.group = value; SettingsModel.keep(tools.groupPreference, value); tools.queryChanged() }
    }
    SortButton {
        objectName: "discoveryFilter"
        anchors.verticalCenter: parent.verticalCenter
        visible: tools.mode === "genres" && (tools.listing || tools.overview)
        directed: false; glyph: Icons.filter; value: tools.scope
        options: [{value:"all",text:I18n.tr("All families", I18n.rev)},
            {value:"library",text:I18n.tr("In my library", I18n.rev)},
            {value:"tags",text:I18n.tr("My genre tags", I18n.rev)}]
        onPicked: value => { tools.scope = value; tools.queryChanged() }
    }
    WorkFilters {
        id: workFilters
        objectName: "workFilters"
        anchors.verticalCenter: parent.verticalCenter
        visible: tools.listing && !tools.recording && (tools.compositions || tools.mode === "compositions" && tools.work)
        offered: tools.filters; excluded: tools.excludedSources; periods: tools.periods; forms: tools.forms
        onSourcesChosen: excluded => tools.sourcesChosen(excluded)
        onChosen: (periods, forms) => { tools.periods = periods; tools.forms = forms; tools.queryChanged() }
    }
    GenreSources {
        anchors.verticalCenter: parent.verticalCenter
        visible: tools.mode === "genres"
        sources: tools.sources; excluded: tools.excludedSources
        onChosen: excluded => tools.sourcesChosen(excluded)
    }
    ViewModeSwitch {
        objectName: "discoveryViewSwitcher"
        anchors.verticalCenter: parent.verticalCenter
        visible: tools.supportsSidebarView
        viewMode: tools.viewMode
        onModeChosen: next => tools.viewModeChosen(next)
    }
    GenreBlockButton { anchors.verticalCenter: parent.verticalCenter; genre: tools.genreKey }
    // A genre's sections, ordered as the Home's: the same button at the end of the title line.
    IconButton {
        objectName: "genreCustomize"
        anchors.verticalCenter: parent.verticalCenter
        visible: tools.overview
        size: Metrics.button32
        round: true
        glyph: Icons.settings
        tip: I18n.tr("Customize", I18n.rev)
        onClicked: tools.customizeRequested()
    }
}
