import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import app.chilpa.pages
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "qrc:/qt/qml/app/chilpa/playlists/qml/Components"

// Explicit row actions own at most one transient page and one open preview.
Item {
    id: actions
    // Where rows are acted on: the collection, or its copy while column filters narrow it.
    required property var window
    // What a refresh reads again: always the collection, which the copy follows.
    property var collection: window
    required property var about
    property bool activePage: false
    property var pendingAction: null
    property string actionError: ""
    property bool refreshPending: false
    // A heart this page gave settled: the next read starts the collection over, as a page
    // change does, so its rows show the new mark. Other reads of an open page are quiet.
    property bool favoriteSettled: false
    property bool silentWork: false
    property bool manualRefreshPending: false
    property var favoriteAction: null
    property int quickIndex: -1
    property var quickAction: ({})
    readonly property var prepared: decode(window.action)
    function decode(text) { try { return JSON.parse(text || "{}") } catch (_) { return {} } }
    // A favorite asked for this row and not settled yet: resolving its row, or sent and awaited.
    function favoriteBusy(token) {
        return !!token && (favoriteAction?.token === token || (pendingAction?.purpose === "favorite" && pendingAction.token === token))
    }
    function reset() {
        pendingAction=null; actionError=""; refreshPending=false; favoriteSettled=false; favoriteAction=null
        silentWork=false; manualRefreshPending=false; quickIndex=-1; quickAction={}
        albumsMenu.close(); tracksMenu.close()
        listPlay=null
    }
    onActivePageChanged: if (!activePage) reset()
    // An action asked of the other window would never be answered here, and the
    // lease and the quick view that window holds are given back before the switch.
    property var heldWindow: null
    Component.onCompleted: heldWindow=window
    onWindowChanged: {
        quickIndex=-1
        if (heldWindow && heldWindow !== window) heldWindow.releaseAction()
        heldWindow=window
        pendingAction=null
        actionError=""
        listPlay=null
    }
    // The preview is the window's that pinned it, which a switch has not replaced yet.
    onQuickIndexChanged: if (quickIndex < 0) {
        quickAction={}
        const held=heldWindow || window
        held.releasePreview()
        Qt.callLater(refreshIfNeeded)
    }
    // The copy, for plays of the whole list shown; null where the page has none.
    property var copy: null
    // A play of the whole list shown, from a track, while the copy prepares it.
    property var listPlay: null
    readonly property var listed: copy ? decode(copy.action) : ({})
    function preparing(token) { return !!token && listPlay?.token === token }
    // Plays the list shown from a track. The copy lists the tracks in the plugin's
    // order, filtered as shown: a filtered row names its place in it (`position`), and
    // an unfiltered row's index is that place. While the copy has not stored the row,
    // or when it answers that the row moved or failed, the row plays as it always did,
    // with its page: once, never a second list play.
    function playList(item,at) {
        if (!activePage || !item.rowToken || pendingAction || listPlay || albumsMenu.visible || tracksMenu.visible || item.available === false) return
        const filtered=window === copy && item.position !== undefined
        const position=filtered ? item.position : at
        const prepared=!!copy && (filtered || at < copy.loaded) && copy.prepareListPlay(position,item.ref || "")
        if (prepared)
            listPlay={token:item.rowToken,item:item,at:at}
        else
            requestAction(item,"play",0,0,false,at)
    }
    function performListPlay() {
        const action=listed, request=listPlay
        // A listed answer nobody waits for (the page left, or the window changed) gives its lease back unread.
        if (!activePage || !request) {
            if (action.listed === true)
                copy.releaseAction()
            return
        }
        if (action.stale || action.failed || action.error) {
            listPlay=null
            requestAction(request.item,"play",0,0,false,request.at)
            return
        }
        if (action.listed !== true || !action.lease || !listedTracks.ready || listedTracks.key !== action.key) return
        // Played before the wait ends: the listed model drops its shelf once nothing waits for it.
        if (action.available !== false && action.trackRow >= 0 && action.trackRow < listedTracks.count) listedTracks.play(action.trackRow)
        listPlay=null
        Qt.callLater(releaseListed)
    }
    function releaseListed() {
        if (!listPlay && copy) copy.releaseAction()
    }
    Connections {
        target:actions.copy
        function onActionChanged() { Qt.callLater(actions.performListPlay) }
        // Other filters show other cards: an open quick view would list another card's tracks.
        function onFiltersChanged() { actions.quickIndex=-1 }
    }
    TrackListModel {
        id: listedTracks
        objectName: "collectionListedTracks"
        kind: key ? "source" : ""
        // Read only for the list play awaited: a late answer never loads its shelf.
        key: actions.activePage && !!actions.listPlay && actions.listed.listed === true ? actions.listed.key || "" : ""
        limit: 0
        playingPath: Player.path
        onReadyChanged: Qt.callLater(actions.performListPlay)
        onCountChanged: Qt.callLater(actions.performListPlay)
    }
    function createPlaylist() { playlistEditor.begin({plugin:about.plugin},"create") }
    Connections { target:Sources; function onRevisionChanged() { actions.catalogChanged() } }
    Connections { target:Library; function onRemoteRevChanged() { actions.catalogChanged() } }
    Connections {
        target:actions.window
        function onActionChanged() { Qt.callLater(actions.performAction) }
    }
    Connections { target:actions.collection; function onBusyChanged() { Qt.callLater(actions.finishWork) } }
    function catalogChanged() {
        if (!activePage) return
        refreshPending=true
        if (favoriteAction && !Sources.favoritePending(about.plugin || "",favoriteAction.ref,Sources.revision)) { favoriteAction=null; favoriteSettled=true }
        Qt.callLater(refreshIfNeeded)
    }
    function refreshIfNeeded() {
        if (!activePage || collection.busy || pendingAction || manualRefreshPending || quickIndex >= 0 || albumsMenu.visible || tracksMenu.visible || !refreshPending) return
        refreshPending=false
        const restart=favoriteSettled
        favoriteSettled=false
        refreshQuietly(restart)
    }
    // Reads the collection again in the background. A quiet read (revalidate) never starts
    // the rows shown over; `restart` reads it as a page change does. It waits, as a catalog
    // change does, for an action asked of a row and for an open menu.
    function refreshQuietly(restart) {
        if (!activePage || collection.busy || manualRefreshPending || quickIndex >= 0 || pendingAction || albumsMenu.visible || tracksMenu.visible) return
        silentWork=true
        if (restart === true) collection.refresh(false)
        else collection.revalidate()
        if (!collection.busy) silentWork=false
    }
    function finishWork() {
        if (!activePage || collection.busy) return
        silentWork=false
        if (manualRefreshPending) { manualRefreshPending=false;collection.refresh(true) }
        else refreshIfNeeded()
    }
    TrackListModel {
        id: tracks
        objectName: "collectionTracks"
        kind: key ? "source" : ""
        // A listed shelf is the listed model's alone; this one would read it again, 100 rows at a time.
        key: actions.activePage && actions.prepared.kind === "track" && actions.prepared.listed !== true ? actions.prepared.key || "" : ""
        limit: 100
        playingPath: Player.path
        onReadyChanged: Qt.callLater(actions.performAction)
    }
    AlbumMenu { id:albumsMenu; objectName:"collectionAlbumMenu"; canExpand:true; onQuick:at=>actions.pinQuick(actions.prepared,at); onClosed:Qt.callLater(actions.releaseAction) }
    TrackMenu { id:tracksMenu; objectName:"collectionTrackMenu"; model:tracks; onClosed:Qt.callLater(actions.releaseAction) }
    SourcePlaylistEditor { id:playlistEditor }
    function refreshCollection() {
        silentWork=false
        if (collection.busy) { manualRefreshPending=true;return }
        collection.refresh(true)
    }
    function requestAction(item,purpose,x,y,on,at) {
        if (!activePage || !item.rowToken || pendingAction || listPlay || albumsMenu.visible || tracksMenu.visible) return
        if (item.available === false && purpose === "play") return
        silentWork=false
        pendingAction={purpose:purpose,token:item.rowToken,x:x || 0,y:y || 0,on:on === true,at:at ?? -1}
        actionError=""
        carryWanted=purpose === "drag"
        if (!window.prepareAction(item.rowToken)) pendingAction=null
    }
    function openItem(item,at) {
        if (["album","playlist"].includes(item.kind) && SettingsModel.quickViewClick) requestQuick(item,at)
        else requestAction(item,item.kind === "track" ? "play" : "open",0,0,false,at)
    }
    function requestQuick(item,at) {
        if (quickIndex === at) { quickIndex=-1;return }
        requestAction(item,"quick",0,0,false,at)
    }
    function pinQuick(action,at) {
        if (!activePage || !action.cardId || !["album","playlist"].includes(action.kind) || !window.pinAction()) return
        quickAction=action
        quickIndex=at
    }
    function showMenu(item,x,y,at) { requestAction(item,"menu",x,y,false,at) }
    // A name in a row opens its page: a record its album page, as the record's own
    // row does, and an artist or a label the source's page.
    function follow(reference) {
        const plugin=about.plugin || ""
        if (!plugin) return
        if (/^(album|playlist):[^:]+/.test(reference)) {
            const card=Sources.referenceCard(plugin,reference)
            if (card) Navigation.go("album",card)
        } else Navigation.goKey("source",plugin+" native:"+reference)
    }
    // A track being dragged keeps its row prepared until it is let go; let go
    // before it was, the answer is released when it arrives.
    property bool carryWanted: false
    property bool carrying: false
    signal carried(var model, int row)
    function endDrag() {
        const held=carrying
        carryWanted=false
        carrying=false
        if (held) Qt.callLater(releaseAction)
    }
    function releaseAction() {
        if (!carrying && !albumsMenu.visible && !tracksMenu.visible && !pendingAction) { window.releaseAction(); refreshIfNeeded() }
    }
    function performAction() {
        if (!activePage || !pendingAction) return
        const action=prepared
        if (action.failed || action.error) { actionError=action.error || "";pendingAction=null;releaseAction();return }
        // The row moved since it was read: the copy reads its rows again, and a new click acts.
        if (action.stale) { pendingAction=null;return }
        if (action.kind === "article" && action.navigationKey) {
            const purpose=pendingAction.purpose
            pendingAction=null
            if (purpose === "open") Navigation.goKey("source",action.navigationKey)
            Qt.callLater(releaseAction)
            return
        }
        if (!action.lease) return
        const request=pendingAction
        if (action.kind === "track" && request.purpose !== "favorite" && (!tracks.ready || tracks.key !== action.key)) return
        pendingAction=null
        if (request.purpose === "favorite") {
            favoriteAction={token:request.token,ref:action.ref}
            Sources.command("native",about.plugin || "",JSON.stringify({action:"favorite",ref:action.ref,on:request.on}))
        }
        else if (request.purpose === "quick") pinQuick(action,request.at)
        else if (request.purpose === "drag") {
            if (carryWanted && action.kind === "track" && action.trackRow >= 0 && action.trackRow < tracks.count) { carrying=true;carried(tracks,action.trackRow) }
        }
        else if (request.purpose === "menu") {
            if (action.kind === "track" && action.trackRow >= 0 && action.trackRow < tracks.count) tracksMenu.show(action.trackRow,request.x,request.y)
            else if (action.cardId && ["album","playlist"].includes(action.kind)) albumsMenu.show(action.cardId,action.title || "",action.artist || "",request.at,request.x,request.y)
        } else if (request.purpose === "play") {
            if (action.available !== false) {
                if (action.kind === "track" && action.trackRow >= 0 && action.trackRow < tracks.count) tracks.play(action.trackRow)
                else if (action.cardId) AlbumActions.play(action.cardId,false)
            }
        } else if (action.cardId && ["album","playlist"].includes(action.kind)) Navigation.go("album",action.cardId)
        else if (action.navigationKey) Navigation.goKey("source",action.navigationKey)
        Qt.callLater(releaseAction)
    }
}
