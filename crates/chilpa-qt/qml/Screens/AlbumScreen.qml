import "qrc:/qt/qml/app/chilpa/playlists/qml/Patterns"
import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.artwork
import app.chilpa.cover.maker
import app.chilpa.details
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns"
import "../Components"
import "../Patterns"
import "qrc:/qt/qml/app/chilpa/sources/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/discovery/qml/Patterns" as DiscoveryUi
import "qrc:/qt/qml/app/chilpa/artwork/qml/Components"
import "qrc:/qt/qml/app/chilpa/playlists/qml/Components" as Lists
import "qrc:/qt/qml/app/chilpa/offline/qml/Components" as OfflineParts
import "qrc:/qt/qml/app/chilpa/tags/qml/Components" as TagParts

// A record (design/06 Album): its header, with the record's tags among its
// chips and the search of its tracks at the end of its buttons, then its
// tracks with a header per disc.
Item {
    id: page
    clip: true
    readonly property alias scrollView: trackList.rows
    property double albumId: Navigation.routeId

    property bool selectionMode: false
    readonly property bool sourcePlaylist: sourceDetails.info.kind === "playlist"
    readonly property bool sourcePlaylistReorderable: sourcePlaylist && sourceDetails.info.reorderable === true
    // A source's record has the source's header; without its plugin the hero
    // stands in, with the search and the tags.
    readonly property bool sourceHeader: sourceDetails.active && (!sourceDetails.item || sourceDetails.item.shown)
    readonly property bool contrasted: sourceHeader && sourceDetails.item ? sourceDetails.item.contrasted : hero.contrasted
    // The search and the order the header holds for the tracks.
    readonly property Item tools: sourceHeader ? (sourceDetails.item ? sourceDetails.item.trailingItem : null) : hero.trailingItem
    property bool presented: false
    Connections {
        target: page.Window.window
        function onFrameSwapped() { if (page.visible) page.presented = true }
    }
    function toggleSelection() { selectionMode = !selectionMode; tracks.clearSelection() }
    function showActions(item, left, top) { const at = item.mapToItem(page, left, top); albumMenu.active = true; albumMenu.item.show(detail.selectedId, detail.title, detail.artist, -1, at.x, at.y) }
    // A source's playlist is shown here too, and its cover is a playlist's.
    readonly property string coverKind: sourcePlaylist ? "playlist" : "album"
    // The cover's own menu, with what it offers now. One that is gone, as a
    // record of a plugin taken out, has nothing to make a cover for.
    function showCoverMenu(item, left, top) {
        const at = item.mapToItem(page, left, top)
        coverMenu.active = true
        coverMenu.item.custom = Artwork.albumChosen(detail.selectedId, Artwork.rev)
        coverMenu.item.showing = detail.art.toString() !== ""
        coverMenu.item.address = Artwork.albumAddress(detail.selectedId, Artwork.rev)
        coverMenu.item.leads = detail.found === false ? [] : [{ id: "make", glyph: Icons.layoutGrid, text: CoverMaker.editable(coverKind, detail.selectedId, CoverMaker.rev) ? I18n.tr("Edit cover…", I18n.rev) : I18n.tr("Create cover…", I18n.rev) }]
        coverMenu.item.popupAt(at.x, at.y)
    }
    function showArtwork() { lightbox.active = true; lightbox.item.show(detail.art) }
    function showInformation() { information.active = true; information.item.open() }
    function showGenres() { genreBrowser.active = true; genreBrowser.item.open() }

    AlbumDetailModel {
        id: detail
        albumId: page.albumId
        contentRev: Library.contentRev + I18n.rev
        remoteRev: Library.remoteRev + Library.remoteArtRev
    }
    // The details panel follows the edition or copy this page shows.
    Binding { target: Details; property: "shown"; when: Details.open && page.visible; value: detail.selectedId; restoreMode: Binding.RestoreNone }
    TrackListModel {
        id: tracks
        objectName: "albumTracks"
        kind: "album"
        albumId: detail.selectedId
        albumPage: detail.tracksRev
        playingPath: Player.path
        // What is typed finds the record's rows here, with nothing asked of
        // the library or the source.
        key: page.tools ? page.tools.typed : ""
        // A source's playlist shows its tracks in the order kept for it.
        order: page.tools ? page.tools.order : "custom"
        ascending: page.tools ? page.tools.ascending : true
        playlistEditable: page.sourcePlaylistReorderable
    }
    onAlbumIdChanged: if (tools) tools.clear()
    // The record's tags, after its label among the header's chips.
    Component {
        id: recordTags
        TagParts.TagLine { objectName: "albumTagLine"; albumId: detail.selectedId; contrasted: page.contrasted }
    }
    // The sort of a source's playlist and the search; a header with less
    // room than they ask for narrows the search.
    Component {
        id: trackTools
        Item {
            readonly property alias typed: find.typed
            readonly property string order: page.sourcePlaylist ? sort.order : "custom"
            readonly property alias ascending: sort.ascending
            readonly property real sortRoom: sort.visible ? sort.width + Metrics.gap8 : 0
            function clear() { find.clear() }
            implicitWidth: sortRoom + Metrics.screenSearch
            implicitHeight: Math.max(sort.height, find.height)
            Lists.PlaylistSortButton { id: sort; anchors.verticalCenter: parent.verticalCenter; visible: page.sourcePlaylist; playlistId: page.sourcePlaylist ? detail.selectedId : 0; kind: page.contrasted ? "backdrop" : "secondary" }
            SettledSearchField { id: find; objectName: "albumTrackSearch"; anchors.right: parent.right; anchors.verticalCenter: parent.verticalCenter; width: Math.max(0, parent.width - parent.sortRoom); backdrop: page.contrasted }
        }
    }
    AlbumHeaderBackground {
        width: page.width
        y: trackList.rows.headerItem ? trackList.rows.headerItem.y - trackList.rows.contentY : 0
        height: Metrics.contentTop + (page.sourceHeader ? sourceDetails.heroHeight : hero.height) + Metrics.gap16
        art: detail.art
        mode: SettingsModel.albumHeader
    }

    Column {
        id: column
        parent: trackList.rows.headerItem || page
        y: Metrics.contentTop
        width: trackList.width
        spacing: Metrics.gap16

        DiscoveryUi.AlbumHero {
            id: hero
            visible: !page.sourceHeader
            width: parent.width
            detail: detail
            selecting: page.selectionMode
            // White over the cover's darkened field, or over the ambient veil only where that veil is dark.
            contrasted: Theme.ambient ? Theme.dark : SettingsModel.albumHeader !== "off" && detail.art.toString() !== ""
            onPlay: tracks.playAll(false)
            onShuffle: tracks.playAll(true)
            onSelectToggle: page.toggleSelection()
            onContext: (left, top) => page.showActions(hero, left, top)
            onArtworkMenu: (left, top) => page.showCoverMenu(hero, left, top)
            onArtwork: page.showArtwork()
            onInformation: page.showInformation()
            onGenresRequested: page.showGenres()
            chipTail: page.sourceHeader ? null : recordTags
            trailing: page.sourceHeader ? null : trackTools
        }

        Loader {
            id: sourceDetails
            width: parent.width
            active: detail.selectedId < 0
            visible: page.sourceHeader
            readonly property var info: item ? item.info : ({})
            readonly property real heroHeight: item ? item.heroHeight : 0
            sourceComponent: SourceRecordDetails {
                width: parent.width; cardId: detail.selectedId; trackModel: tracks; record: detail
                selecting: page.selectionMode
                onArtwork: page.showArtwork()
                onInformation: page.showInformation()
                onGenresRequested: page.showGenres()
                onSelectToggle: page.toggleSelection()
                onContext: (left, top) => page.showActions(sourceDetails, left, top)
                onArtworkMenu: (left, top) => page.showCoverMenu(sourceDetails, left, top)
                chipTail: page.sourceHeader ? recordTags : null
                trailing: page.sourceHeader ? trackTools : null
            }
        }

        // The header's rule, which also says how the record made available offline goes.
        OfflineParts.OfflineLine { objectName: "albumOfflineLine"; width: parent.width; kind: "album"; selected: JSON.stringify([detail.selectedId]) }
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
        showArtist: page.sourcePlaylist
        showAlbum: page.sourcePlaylist
        sourcePlaylistArt: page.sourcePlaylist
        showArt: sourcePlaylistArt
        model: tracks
        selectionMode: page.selectionMode
        reorderable: page.sourcePlaylistReorderable && tracks.order === "custom" && !page.selectionMode && tracks.key === ""

        footer: Loader {
            objectName: "albumRecommendationsLoader"
            width: trackList.width
            height: item ? item.implicitHeight : 1
            active: page.presented && detail.found === true
            asynchronous: true
            property double albumId: detail.selectedId
            property Flickable viewport: trackList.rows
            property var shelves: (sourceDetails.info.shelves || []).filter(shelf => !(shelf.id === "tracks" && shelf.kind === "track"))
            source: "qrc:/qt/qml/app/chilpa/sources/qml/Patterns/AlbumRecommendations.qml"
        }
    }

    Shortcut { sequence: "Alt+Up"; enabled: !InputLayers.blocksShortcuts(page.Window.window) && trackList.reorderable; onActivated: tracks.moveInPlaylist(tracks.selectedRow(), -1) }
    Shortcut { sequence: "Alt+Down"; enabled: !InputLayers.blocksShortcuts(page.Window.window) && trackList.reorderable; onActivated: tracks.moveInPlaylist(tracks.selectedRow(), 1) }
    Loader { id: albumMenu; objectName: "albumActionMenuLoader"; active: false; sourceComponent: AlbumMenu {} }
    Loader { id: lightbox; active: false; sourceComponent: CoverLightbox {} }
    Loader {
        id: genreBrowser
        active: false
        sourceComponent: DiscoveryUi.AlbumGenreBrowser { albumId: detail.selectedId; onFinished: genreBrowser.active = false }
    }
    Loader {
        id: coverMenu
        objectName: "albumCoverMenuLoader"
        active: false
        sourceComponent: CoverMenu {
            onExtra: CoverMaker.request(page.coverKind, detail.selectedId)
            onPictureAsked: Artwork.chooseAlbum(detail.selectedId)
            onForget: Artwork.forgetAlbum(detail.selectedId)
            onView: page.showArtwork()
            onSave: Artwork.saveAlbum(detail.selectedId, detail.title)
        }
    }
    Loader {
        id: information
        objectName: "albumInformationLoader"
        active: false
        sourceComponent: AlbumInfoModal { albumId: detail.selectedId; art: detail.art; summary: detail.summary }
    }
    Loader {
        active: page.selectionMode && tracks.selectedCount > 0
        z: 2
        x: (page.width - width) / 2
        y: page.height - height - Metrics.selectionBottom
        sourceComponent: PlaylistSelectionBar {
            model: tracks
            playlistName: detail.title
            canRemove: false
            onFinished: {
                tracks.clearSelection()
                page.selectionMode = false
            }
        }
    }
}
