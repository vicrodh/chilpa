import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import app.chilpa.pages
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/sources/qml/Components"
import "qrc:/qt/qml/app/chilpa/query/qml/Theme/CopyMessages.js" as CopyMessages
import "../Components"

// The top of a plugin collection under its entity header, shared by its list, its grid
// and the wait for its header: the title, the tabs, the controls, what went wrong, and in
// a grid the column filter trail, which a list pins over its rows instead.
Column {
    id: heading

    // The collection's header and state, as the screen decodes them, and its route.
    required property var about
    property var state: ({})
    property string source: ""
    property bool active: false
    // "list", "grid", or "" while the view is not chosen yet.
    property string shownMode: ""
    required property var viewMode
    // The screen's CollectionActions and CollectionFiltering.
    required property var actions
    property var filtering: null
    // The collection is reading its rows.
    property bool busy: false
    // What the grid trail's checklist measures its height against.
    property Item viewport: null
    readonly property bool filtered: !!filtering && filtering.filtered

    // `below` is the space left under the last visible child. A grid's first card starts one
    // selection ring lower, as in the albums grid; known from the start, since a header that grows
    // after the view placed itself moves it. The filter trail brings its own gap, as Tracks spaces
    // its trail, so under it a grid keeps only its ring.
    property real below: (filtered && shownMode !== "" ? 0 : Metrics.gap12) + (shownMode === "grid" ? Metrics.cardRing : 0)
    bottomPadding: below
    spacing: Metrics.gap16

    Text {
        visible: !heading.about.entity
        text: heading.about.title || I18n.tr("Library", I18n.rev)
        textFormat: Text.PlainText
        font.pointSize: Type.title
        font.weight: Type.bold
        color: Theme.color.textPrimary
    }
    Flickable {
        width: parent.width
        visible: tabs.model.length > 0
        height: visible ? tabs.implicitHeight : 0
        contentWidth: tabs.implicitWidth
        contentHeight: height
        clip: true
        interactive: contentWidth > width
        flickableDirection: Flickable.HorizontalFlick
        boundsBehavior: Flickable.StopAtBounds
        SourceTabs {
            id: tabs
            objectName: "collectionTabs"
            model: heading.about.show_tabs === true ? heading.about.tabs || [] : []
            navigate: key => {
                const saved = SettingsModel.kept("ui.source.collection." + key)
                Navigation.goKey("source", saved && NativePages.sameNavigation(saved, key, Sources.revision) ? saved : key)
            }
        }
    }
    CollectionControls {
        width: parent.width
        source: heading.source
        about: heading.about
        viewMode: heading.viewMode
        busy: heading.busy
        silentWork: heading.actions.silentWork
        active: heading.active
        onRefreshRequested: heading.actions.refreshCollection()
        onCreatePlaylistRequested: heading.actions.createPlaylist()
    }
    Text {
        width: parent.width
        visible: !!heading.state.error || !!heading.actions.actionError
        text: heading.actions.actionError ? CopyMessages.said(heading.actions.actionError, I18n) : heading.state.error || ""
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        color: Theme.color.textSecondary
    }
    PillButton {
        visible: heading.state.stale === true
        text: I18n.tr("Reload", I18n.rev)
        enabled: !heading.busy
        onClicked: heading.actions.refreshCollection()
    }
    // A grid has no pinned strip: its trail sits here, 10 px under the controls as in the list.
    Loader {
        width: parent.width
        active: heading.shownMode === "grid" && heading.filtered
        visible: active
        sourceComponent: CollectionFilterBar {
            filtering: heading.filtering
            viewport: heading.viewport
            lead: Metrics.gap10 - heading.spacing // derived: 10 px under the controls, past the column's own spacing
        }
    }
}
