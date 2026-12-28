import QtQuick
import QtQuick.Window
import app.chilpa
import app.chilpa.kit
import app.chilpa.playlists
import app.chilpa.devices
import app.chilpa.artwork
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/offline/qml/Components" as OfflineParts
import "qrc:/qt/qml/app/chilpa/cover/maker/qml/Patterns" as Covers
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "qrc:/qt/qml/app/chilpa/qml/Patterns"
import "../Components"
import "../Patterns"

// A playlist of the library, laid out as a source's playlist is on its
// record page: the header over its cover, the bar between two rules with
// its order, what is typed to find a row and how much it holds, then its
// tracks. A track's menu here can take it out of the playlist.
Item {
    id: page
    clip: true
    readonly property alias scrollView: trackList.rows

    property int playlistId: Navigation.routeId
    // A server answers after the change was asked: the library's turn too.
    readonly property int rev: Playlists.rev + Library.contentRev
    readonly property string playlistName: Playlists.name(playlistId, page.rev)
    readonly property bool editable: Playlists.editable(playlistId, Playlists.rev)
    // A music server's own playlist: it plays as a whole, and its tracks are
    // changed through the server, while the account may, nothing else of it
    // is on its way there and nothing holds it (`held` says what).
    readonly property var server: JSON.parse(PlaylistManager.serverPlaylist(playlistId, page.rev) || "{}")
    readonly property bool ofServer: server.icon !== undefined
    // An occasion list: the library writes it from its tags.
    readonly property bool followsTags: PlaylistManager.followsTags(playlistId, page.rev)
    readonly property bool changeable: (editable && !followsTags) || (ofServer && server.writable === true && server.pending !== true && !server.held)
    // A server playlist's cover comes in with `Playlists.rev`: a sync's
    // changes of the library read none of them again. A cover chosen for one
    // of its records does.
    readonly property var covers: Playlists.covers(playlistId, Playlists.rev + Artwork.rev)
    // The order the playlist keeps for its tracks, chosen with its sort button.
    readonly property string order: sort.order
    readonly property bool ascending: sort.ascending
    property bool selectionMode: false
    // White only over the cover's darkened field. On the dynamic background a
    // playlist reads in the theme's own colors, as QBZ's playlist page does.
    readonly property bool contrasted: SettingsModel.albumHeader !== "off" && page.covers.length > 0 && !Theme.ambient

    onPlaylistIdChanged: find.clear()

    TrackListModel {
        id: tracks
        objectName: "playlistTracks"
        kind: "playlist"
        albumId: page.playlistId
        // A source track's cover arrives after the list is drawn.
        filterRev: Playlists.rev + Library.contentRev + Library.remoteRev + Library.remoteArtRev
        playingPath: Player.path
        order: page.order
        ascending: page.ascending
        playlistEditable: page.changeable
        key: find.typed
    }
    AlbumHeaderBackground {
        width: page.width
        y: trackList.rows.headerItem ? trackList.rows.headerItem.y - trackList.rows.contentY : 0
        height: Metrics.contentTop + hero.height + Metrics.gap16
        art: page.covers.length > 0 ? page.covers[0] : ""
        mode: SettingsModel.albumHeader
    }

    Column {
        id: column
        parent: trackList.rows.headerItem || page
        y: Metrics.contentTop
        width: trackList.width
        spacing: Metrics.gap16

        PlaylistHeader {
            id: hero
            objectName: "playlistHero"
            width: parent.width
            name: page.playlistName
            // The library's own lists are Chilpa's, as the Home's cards name them.
            sourceName: page.editable ? "Chilpa" : Playlists.sourceName(page.playlistId, Playlists.rev)
            sourceIcon: page.editable ? "qrc:/qt/qml/app/chilpa/kit/assets/logo.png" : page.server.icon || ""
            covers: page.covers
            // One made here for a server that makes a playlist only with
            // tracks in it waits for them: it says where they will take it.
            meta: page.server.unsent === true ? I18n.trArgs("Pending: it will be sent to {} with its first tracks.", [page.server.server || ""], I18n.rev)
                : (tracks.count > 0 || find.typed !== "" ? tracks.summary : I18n.tr("Empty. Add tracks from any list with a right click.", I18n.rev))
                + (page.server.left_out > 0 ? " · " + I18n.trCount("{} track on the server is not in your library", "{} tracks on the server are not in your library", page.server.left_out, I18n.rev) : "")
            description: Playlists.description(page.playlistId, page.rev)
            markKey: page.playlistId > 0 ? page.playlistId.toString() : ""
            canPlay: page.editable || page.ofServer
            canSelect: page.changeable && tracks.count > 0
            selecting: page.selectionMode
            contrasted: page.contrasted
            onPlay: tracks.playAll(false)
            onShuffle: tracks.playAll(true)
            onContext: (left, top) => {
                const at = hero.mapToItem(page, left, top)
                playlistActions.show(at.x, at.y)
            }
            coverEditable: page.playlistId !== 0
            onArtworkMenu: (left, top) => {
                const at = hero.mapToItem(page, left, top)
                coverActions.popupAt(at.x, at.y)
            }
            onSelectToggle: {
                page.selectionMode = !page.selectionMode
                tracks.clearSelection()
            }
        }

        // The header's rule, which also says how the playlist made available offline goes.
        OfflineParts.OfflineLine { objectName: "playlistOfflineLine"; width: parent.width; kind: "playlist"; selected: JSON.stringify([page.playlistId]) }

        Item {
            width: parent.width
            height: Math.max(Metrics.gap16, find.height)
            Row {
                anchors.verticalCenter: parent.verticalCenter
                anchors.left: parent.left
                anchors.right: sort.left
                anchors.rightMargin: Metrics.gap16
                spacing: Metrics.gap6
                visible: hint.text !== ""
                Icon { glyph: Icons.infoCircle; size: Metrics.iconSm; color: Theme.color.textTertiary }
                Text {
                    id: hint; objectName: "playlistHint"
                    width: parent.width - Metrics.iconSm - parent.spacing
                    elide: Text.ElideRight
                    text: page.server.pending === true ? I18n.trArgs("Sending the change to {}…", [page.server.server || ""], I18n.rev)
                        : page.server.held ? page.server.held
                        : page.selectionMode && tracks.selectedCount === 0 ? I18n.tr("Click tracks to select them; Shift selects a range.", I18n.rev)
                        : page.order !== "custom" || find.typed !== "" ? ""
                        : page.changeable ? I18n.tr("Drag or use ↑↓ to keep a custom order.", I18n.rev) : page.followsTags ? I18n.tr("Its tags choose what it holds.", I18n.rev) : I18n.tr("This source owns the order.", I18n.rev)
                    font.pointSize: Type.meta
                    color: Theme.color.textTertiary
                }
            }
            PlaylistSortButton {
                id: sort
                playlistId: page.playlistId
                anchors.right: find.left
                anchors.rightMargin: Metrics.gap8
                anchors.verticalCenter: parent.verticalCenter
            }
            SettledSearchField {
                id: find
                objectName: "playlistTrackSearch"
                anchors.right: summary.left
                anchors.rightMargin: Metrics.gap16
                anchors.verticalCenter: parent.verticalCenter
                width: Metrics.screenSearch
            }
            Text {
                id: summary
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                text: tracks.summary
                font.pointSize: Type.meta
                color: Theme.color.textSecondary
            }
        }

        Rectangle { width: parent.width; height: 1; color: Theme.color.strokeHairline }
    }

    TrackList {
        id: trackList
        anchors.fill: parent
        anchors.leftMargin: Metrics.contentX
        anchors.rightMargin: Metrics.contentX
        scrollbarOverlay: page
        scrollbarEdge: page.width - Metrics.contentX - Metrics.gap12
        scrollGutter: 0
        introHeight: column.y + column.height + Metrics.gap16
        bottomInset: Metrics.contentBottom
        header: tracks.count > 0
        model: tracks
        sortable: false
        order: page.order
        selectionMode: page.selectionMode
        // Rows found by what is typed are not the whole order to move in.
        reorderable: page.changeable && page.order === "custom" && !page.selectionMode && find.typed === ""
    }

    QueueMenu {
        id: playlistActions
        model: tracks
        laterLabel: page.playlistName
        canRemove: page.editable
        canExport: page.playlistId > 0
        offlinePlaylistId: page.playlistId
        onRemove: { deletion.targetId = page.playlistId; deletion.open() }
        onExportList: plain => PlaylistManager.exportList(page.playlistId, plain)
        beside: Prefs.collectionsOn && page.playlistId !== 0 ? [{text: I18n.tr("Add to collection…", I18n.rev), act: "collect", glyph: Icons.stack2, extra: true}] : []
        // A streaming service's playlist has no files to copy: it stays greyed.
        extras: page.playlistId !== 0 ? [{separator: true}, {text: I18n.tr("Sync to device…", I18n.rev), act: "sync", extra: true, enabled: page.editable || page.ofServer}] : []
        onExtraChosen: entry => { if (entry.act === "collect") Mixtapes.ask("playlist", JSON.stringify([page.playlistId])); else if (DeviceSync.usePlaylist(page.playlistId)) Navigation.go("deviceSync", 0) }
    }

    Covers.PlaylistCoverActions { id: coverActions; anchors.fill: parent; playlistId: page.playlistId; name: page.playlistName; covers: page.covers }

    PlaylistSelectionBar {
        visible: page.selectionMode && tracks.selectedCount > 0
        z: 2
        model: tracks
        playlistName: page.playlistName
        canRemove: page.changeable
        x: (page.width - width) / 2
        y: page.height - height - Metrics.selectionBottom
        onFinished: {
            tracks.clearSelection()
            page.selectionMode = false
        }
    }

    // The playlist's own order is changed a place at a time.
    Shortcut {
        sequence: "Alt+Up"
        enabled: !InputLayers.blocksShortcuts(page.Window.window) && (page.changeable && page.order === "custom" && find.typed === "")
        onActivated: tracks.moveInPlaylist(tracks.selectedRow(), -1)
    }
    Shortcut {
        sequence: "Alt+Down"
        enabled: !InputLayers.blocksShortcuts(page.Window.window) && (page.changeable && page.order === "custom" && find.typed === "")
        onActivated: tracks.moveInPlaylist(tracks.selectedRow(), 1)
    }
    ConfirmationDialog {
        id: deletion
        property int targetId: 0
        title: I18n.tr("Delete playlist?", I18n.rev)
        message: I18n.tr("This permanently removes the playlist and its saved order.", I18n.rev)
        confirmText: I18n.tr("Delete", I18n.rev)
        destructive: true
        onConfirmed: Playlists.remove(targetId)
    }

}
