import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import app.chilpa.pages
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "qrc:/qt/qml/app/chilpa/sources/qml/Components"
import "qrc:/qt/qml/app/chilpa/sources/qml/Patterns"
import "../Components"
import "../Patterns"

Item {
    id: page
    required property string source
    property bool leaving: false
    property var scrollMemory: null
    property bool completed: false
    readonly property var scrollView: views.item?.scrollView ?? null
    readonly property bool activePage: visible && !leaving
    readonly property var state: decode(collection.document)
    readonly property var about: state.header || ({})
    property bool restorePending: true
    property double seenGeneration: 0
    // The view on screen, "grid" or "list". None is built until the header, or an error,
    // says what the collection holds; then it follows the mode only through switchView().
    property string shownMode: ""
    readonly property bool known: !!state.header || !!state.error
    onKnownChanged: Qt.callLater(showView)
    readonly property bool loading: collection.count === 0 && (collection.busy || about.updating === true) && !state.error
    function decode(text) { try { return JSON.parse(text || "{}") } catch (_) { return {} } }
    function activate() {
        if (activePage) openCollection()
        else {
            actions.reset()
            visible ? collection.retire() : collection.close()
        }
    }
    function openCollection() {
        restorePending=true; seenGeneration=0; actions.reset()
        // Another collection's kinds must not decide this one's shape.
        collectionMode.sample=[]
        collection.open(source)
    }
    onSourceChanged: if (completed && activePage) openCollection()
    onActivePageChanged: if (completed) { activePage ? Qt.callLater(activate) : activate() }
    onVisibleChanged: if (completed && !visible) collection.close()
    Component.onCompleted: { completed=true; activate(); showView() }
    Component.onDestruction: collection.close()
    NativeCollectionModel { id:collection; objectName:"nativeCollectionModel"; active:page.activePage }
    CollectionViewMode {
        id:collectionMode
        plugin:page.about.plugin || ""
        base:page.about.base_key || page.source
        // base_key is the route with no filters and no order: only that page may decide the shape.
        unfiltered:!page.about.base_key || page.source === page.about.base_key
        kinds:page.about.kinds
        // Read after the header that changed it is in: reading inside its bindings loops on them.
        onNeedsSampleChanged:Qt.callLater(page.readSample)
        onModeChanged:page.switchView()
    }
    // Built once the header is in and its bindings settled, so a list never builds a grid first.
    // A header that comes back after a close, or with a new query, may switch the view.
    function showView() {
        if (!completed || !known) return
        if (shownMode !== "") return switchView()
        shownMode=collectionMode.mode
        Qt.callLater(restorePosition)
    }
    // A switch keeps the entry at the top in view, or the start while the header shows,
    // and reads nothing again. Without a header (closed, or a query on its way) the mode is
    // only a default, and the view keeps what it shows.
    function switchView() {
        if (!completed || shownMode === "" || !about.plugin || shownMode === collectionMode.mode) return
        const carry=!restorePending && !!scrollView, at=carry ? topEntry() : -1
        actions.quickIndex=-1
        shownMode=collectionMode.mode
        if (carry) Qt.callLater(placeAt,at)
    }
    // The entry at the top, the first clear of the list's column names once they stay in view.
    function topEntry() {
        const view=scrollView, header=view.headerItem, top=view.contentY+(views.item.overlap || 0)
        if (header && header.y+header.height > view.contentY) return -1
        let index=view.indexAt(0,top)
        if (index < 0) index=view.indexAt(0,top+view.spacing)
        return index < 0 ? -1 : index*Math.max(1,views.item.columns)
    }
    function showEntry(at) {
        scrollView.positionViewAtIndex(Math.floor(at/Math.max(1,views.item.columns)),ListView.Beginning)
        scrollView.contentY-=views.item.overlap || 0
    }
    function placeAt(at) {
        if (!scrollView) return
        scrollView.forceLayout()
        if (at < 0) scrollView.contentY=scrollView.originY-scrollView.topMargin
        else showEntry(at)
        // The router's memory keeps this place, not the pixels of the other view.
        if (scrollMemory) scrollMemory.cancel()
        seekViewport()
    }
    // Kinds of the first rows, read only while the view still has to decide its shape.
    function readSample() {
        if (!collectionMode.needsSample) return
        const kinds=[]
        for (let i=0;i<Math.min(collection.count,20);++i) kinds.push(decode(collection.entry(i,collection.revision)).kind)
        // Rows the window no longer holds say nothing: the kinds last read stand, so the view does not flip.
        if (kinds.some(kind=>!!kind)) collectionMode.sample=kinds.filter(kind=>!!kind)
    }
    CollectionActions { id:actions; window:collection; about:page.about; activePage:page.activePage }
    PulseClock { slow:true; minimumInterval:100; running:page.activePage && collection.busy; onTriggered:collection.poll() }
    Timer {
        interval:Math.max(250,Math.min(60000,page.about.refresh_after_ms || page.about.retry_after_ms || 1000))
        running:page.activePage && actions.quickIndex < 0 && !collection.busy && page.about.updating === true && page.about.request_pending !== true
        repeat:true
        onTriggered:actions.refreshQuietly()
    }
    // Only the row count is virtualized; no full-library ListModel is built.
    QtObject {
        id: rows
        readonly property int maxRows: 0
        readonly property bool mixed: false
        readonly property int rev: collection.revision
        property alias expanded: actions.quickIndex
        function albumId(at,rev) { return at === actions.quickIndex ? actions.quickAction.cardId || 0 : 0 }
    }
    // Shared by every view of a collection; `below` is the space left under its last visible child.
    Component {
        id:collectionHeader
        Column {
            // A grid's first card starts one selection ring lower, as in the albums grid. Known
            // from the start: a header that grows after the view placed itself moves it.
            property real below:page.shownMode === "grid" ? Metrics.gap12 + Metrics.cardRing : Metrics.gap12
            bottomPadding:below
            width:views.width
            spacing:Metrics.gap16
            SourceEntityHeader {
                width:parent.width
                currentPage:page.activePage
                info:page.about.entity ? Object.assign({}, page.about.entity, {chosen_art:NativePages.referenceCoverOverride(page.about.plugin || "",page.about.entity.ref || "",Library.remoteArtRev)}) : ({})
            }
            Text { visible:!page.about.entity; text:page.about.title || I18n.tr("Library",I18n.rev); textFormat:Text.PlainText; font.pointSize:Type.title; font.weight:Type.bold; color:Theme.color.textPrimary }
            Flickable {
                width:parent.width
                visible:tabs.model.length > 0
                height:visible ? tabs.implicitHeight : 0
                contentWidth:tabs.implicitWidth
                contentHeight:height
                clip:true
                interactive:contentWidth > width
                flickableDirection:Flickable.HorizontalFlick
                boundsBehavior:Flickable.StopAtBounds
                SourceTabs {
                    id:tabs
                    objectName:"collectionTabs"
                    model:page.about.show_tabs === true ? page.about.tabs || [] : []
                    navigate:key=>{
                        const saved=SettingsModel.kept("ui.source.collection."+key)
                        Navigation.goKey("source",saved && NativePages.sameNavigation(saved,key,Sources.revision) ? saved : key)
                    }
                }
            }
            CollectionControls {
                width:parent.width; source:page.source; about:page.about
                viewMode:collectionMode; busy:collection.busy; silentWork:actions.silentWork; active:page.activePage
                onRefreshRequested:actions.refreshCollection()
                onCreatePlaylistRequested:actions.createPlaylist()
            }
            Text { width:parent.width; visible:!!page.state.error || !!actions.actionError; text:actions.actionError || page.state.error || ""; textFormat:Text.PlainText; wrapMode:Text.Wrap; color:Theme.color.textSecondary }
            PillButton { visible:page.state.stale === true; text:I18n.tr("Reload",I18n.rev); enabled:!collection.busy; onClicked:actions.refreshCollection() }
        }
    }
    Loader {
        id:views
        anchors.fill:parent
        anchors.leftMargin:Metrics.contentX; anchors.rightMargin:Metrics.contentX
        sourceComponent:page.shownMode === "list" ? listView : page.shownMode === "grid" ? gridView : page.loading ? waitingView : null
        // The screen's pieces under names the views' own properties do not hide.
        readonly property Item screen: page
        readonly property var window: collection
        readonly property var rowActions: actions
    }
    // While the header is on its way: the title, the controls and the skeleton, and no view yet.
    Component {
        id:waitingView
        Column {
            topPadding:Metrics.contentTop
            Loader { width:parent.width; sourceComponent:collectionHeader }
            Loader { width:parent.width; sourceComponent:collectionFooter }
        }
    }
    Component {
        id:listView
        CollectionList {
            page:views.screen; collection:views.window; actions:views.rowActions; viewMode:collectionMode
            topMargin:Metrics.contentTop; bottomMargin:Metrics.contentBottom
            header:collectionHeader
            footer:collectionFooter
        }
    }
    Component {
        id:gridView
        CollectionGrid {
            page:views.screen; collection:views.window; actions:views.rowActions; model:rows
            topMargin:Metrics.contentTop; bottomMargin:Metrics.contentBottom
            header:collectionHeader
            footer:collectionFooter
        }
    }
    // Under the last row: the skeleton while the first rows load, "No results", or the next page coming.
    Component {
        id:collectionFooter
        Column {
            width:views.width
            spacing:Metrics.gap16
            // A grid's skeleton draws its own selection ring, which the header already left.
            topPadding:page.loading && page.shownMode === "grid" ? -Metrics.cardRing : 0
            Loader {
                objectName:"collectionSkeleton"
                width:parent.width
                active:page.loading
                visible:active
                sourceComponent:ShelfSkeleton {
                    readonly property real pitch:tracks ? views.item?.rowHeight || Metrics.rowRich : cardWidth + Metrics.cardTextGap + Metrics.cardTextHeight
                    tracks:page.shownMode === "list"
                    oneRow:false
                    headerHeight:0
                    trackRowHeight:pitch
                    count:tracks ? Math.min(Metrics.trackSkeletonMaxRows,Math.ceil(views.height/pitch)) : Math.max(1,columns)*Math.ceil(views.height/pitch)
                }
            }
            Text { objectName:"collectionEmpty"; visible:!collection.busy && !page.about.updating && collection.count === 0 && !page.state.error; text:I18n.tr("No results",I18n.rev); color:Theme.color.textSecondary }
            BusyIndicator { objectName:"collectionPagingFeedback";visible:collection.busy && !actions.silentWork && collection.count > 0; width:Metrics.button32; height:width; running:visible && page.activePage }
        }
    }
    function seekViewport() {
        const shown=views.item
        if (!activePage || restorePending || !scrollView) return
        let first=collection.count
        for (const row of scrollView.contentItem.children) {
            const at=row.first ?? row.rowIndex
            if (at !== undefined && row.y+row.height > scrollView.contentY && row.y < scrollView.contentY+scrollView.height)
                first=Math.min(first,at)
        }
        if (first === collection.count) first=0
        collection.seek(first,first+(Math.ceil(height/shown.rowHeight)+2)*Math.max(1,shown.columns)-1)
    }
    Connections { target:page.scrollView; function onContentYChanged() { Qt.callLater(page.seekViewport) } }
    onHeightChanged:Qt.callLater(seekViewport)
    Connections {
        target:collection
        function onCountChanged() { Qt.callLater(page.seekViewport) }
        function onRevisionChanged() { page.readSample() }
        function onDocumentChanged() { Qt.callLater(page.restorePosition) }
    }
    function restorePosition() {
        if (!activePage || !collection.count || !scrollView) return
        const generation=state.generation || 0
        if (seenGeneration && generation !== seenGeneration) { restorePending=true; actions.quickIndex=-1 }
        seenGeneration=generation
        if (!restorePending) return
        restorePending=false
        const anchor=Math.max(0,Math.min(state.anchorIndex || 0,collection.count-1))
        if (scrollMemory) scrollMemory.restore()
        else if (anchor > 0) showEntry(anchor)
        Qt.callLater(seekViewport)
    }
}
