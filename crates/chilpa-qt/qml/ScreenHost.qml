import QtQuick
import app.chilpa
import app.chilpa.sources
import app.chilpa.immersive
import "qrc:/qt/qml/app/chilpa/immersive/qml/Components"
import "Screens"
import "qrc:/qt/qml/app/chilpa/sources/qml/Screens"
import app.chilpa.pages
import "qrc:/qt/qml/app/chilpa/discovery/qml/Screens"
import "qrc:/qt/qml/app/chilpa/metadata/qml/Screens"
import "qrc:/qt/qml/app/chilpa/folders/qml/Screens"
import "qrc:/qt/qml/app/chilpa/folders/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/stats/qml/Screens"
import "qrc:/qt/qml/app/chilpa/tags/qml/Screens"
import "qrc:/qt/qml/app/chilpa/playlists/qml/Screens"
import "qrc:/qt/qml/app/chilpa/devices/qml/Screens"
import "qrc:/qt/qml/app/chilpa/offline/qml/Screens"
import "qrc:/qt/qml/app/chilpa/controls/qml/Screens"
import "qrc:/qt/qml/app/chilpa/controls/qml/Components" as Driving
import "qrc:/qt/qml/app/chilpa/playlists/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/sources/qml/Patterns"
// I acknowledge the route before I mount its view (frontend ADR-0014).
PageTransition {
    id: host
    visible: !Immersive.open
    retainedScreens: ["folders", "settings"]
    property bool panelAside: false
    Binding { target: CardLayout; property: "viewportWidth"; value: host.width }
    Connections { target: Navigation; function onRouteRequested() { host.request(true) } }
    Driving.FrameSettlement { navigation: Navigation; router: host }
    onPreparingRoute: {
        if (Navigation.prepare()) Sources.refresh()
        panelAside = Navigation.screen === "metadata" || Navigation.screen === "folderMetadata"
    }
    // Every route ends in its visit, for each page to keep its place per visit.
    route: [Navigation.active, Navigation.screen, Navigation.routeId, Navigation.routeKey, Navigation.visit].join("\u001f")
    Driving.WindowRequests {}
    readonly property var sourceDocument: JSON.parse(Sources.snapshot || "{}")
    readonly property bool medium: ["radio", "podcasts"].indexOf(sourceDocument.medium) >= 0
    readonly property url displayEntry: screen === "source" && routeKey.indexOf(" ") < 0 ? Sources.display(routeKey, Sources.revision) : ""
    readonly property var music: screen === "source" && String(displayEntry) === "" && !(medium && sourceDocument.source === routeKey) ? JSON.parse(NativePages.presentation(routeKey,Library.remoteRev+Sources.revision) || "{}") : ({})

    sourceComponent: {
        if (screen === "source" && String(displayEntry) !== "") return pluginDisplay
        if (screen === "source" && medium && sourceDocument.source === routeKey) return mediaSource
        if (music.music === true) return nativeSource
        switch (screen) {
        case "home": return home
        case "library": return library
        case "album": return album
        case "albums": return albums
        case "tracks": return tracks
        case "artists": return artists
        case "genres": case "labels": case "composers": case "compositions": case "conductors": case "ensembles": case "soloists": return discovery
        case "artist": return artist
        case "artistScene": return artistScene
        case "settings": return settings
        case "pluginDownloads": return pluginDownloads
        case "libraryFolders": return libraryFolders
        case "offlineMusic": return offlineMusic
        case "folders": return folders
        case "openMedia": return openMedia
        case "playlist": return playlist
        case "playlistManager": case "playlistImport": return playlists
        case "deviceSync": return deviceSync
        case "metadata": return metadata
        case "folderMetadata": return folderMetadata
        case "listenlist": return listenlist
        case "search": return searchResults
        case "stats": return stats
        case "tags": return tags
        // A period or an instrument opened whole; without one it is a tab.
        case "slopLists": case "blacklist": case "smartPlaylist": case "collections": case "collection": case "moods": case "mood": case "periods": case "instruments": return routeKey === "" && ["periods", "instruments"].includes(screen) ? discovery : loadedScreen
        case "listeningHistory": case "listeningRecap": case "listeningRanking": return listening
        case "source": return source
        case "sourceEntry": return medium ? mediaDetail : sourceEntry
        default: return pending
        }
    }
    Component { id: home; HomeScreen {} }
    Component { id: pluginDisplay; PluginDisplayScreen { pluginId: host.routeKeyOf(parent); entry: host.displayEntry } }
    Component { id: library; LibraryScreen {} }
    Component { id: album; AlbumScreen { albumId: host.routeIdOf(parent) } }
    Component { id: albums; AlbumsScreen {} }
    Component { id: tracks; TracksScreen {} }
    Component { id: artists; ArtistsScreen { visit: (parent?.pageRoute || "").split("\u001f")[4] || "" } }
    Component { id: discovery; DiscoveryScreen { mode: (parent?.pageRoute || "").split("\u001f")[1] || "genres"; routeKey: host.routeKeyOf(parent); visit: (parent?.pageRoute || "").split("\u001f")[4] || "" } }
    // The library's artist is drawn by the same page as a source's.
    Component { id: artist; ArtistPage { key: "local artist:" + host.routeKeyOf(parent) } }
    Component { id: artistScene; ArtistScene {} }
    Component { id: settings; SettingsScreen { routeSection: host.routeKeyOf(parent); purchaseCard: purchaseAlbumCard } }
    Component { id: pluginDownloads; PluginDownloadsScreen { pluginId: host.routeKeyOf(parent); purchaseCard: purchaseAlbumCard } }
    Component { id: purchaseAlbumCard; PurchaseAlbumCard {} }
    Component { id: libraryFolders; LibraryFoldersScreen {} }
    Component { id: offlineMusic; OfflineMusicScreen {} }
    Component { id: folders; FoldersScreen { routeKey: host.routeKeyOf(parent) } }
    Component { id: openMedia; OpenMediaScreen {} }
    Component { id: playlist; PlaylistScreen { playlistId: host.routeIdOf(parent) } }
    Component { id: deviceSync; DeviceSyncScreen {} }
    Component { id: playlists; PlaylistManagerScreen { route: parent?.pageRoute || "" } }
    Component { id: listenlist; Loader {
        readonly property var scrollView: item ? item.scrollView : null; readonly property string scrollScope: item ? item.scrollScope : ""
        Component { id: scope; CompactScope {} }
        Component.onCompleted: setSource("qrc:/qt/qml/app/chilpa/queues/qml/Screens/ListenListScreen.qml", { visualizerFeed: Visualizer, visualizationsReady: true, scopeRenderer: scope })
    } }
    Component { id: searchResults; SearchScreen { query: host.routeKeyOf(parent) } }
    Component { id: metadata; MetadataScreen { albumId: host.routeIdOf(parent); routeKey: host.routeKeyOf(parent) } }
    Component { id: folderMetadata; FolderMetadataScreen { routeKey:host.routeKeyOf(parent) } }
    Component { id: stats; StatsScreen {} }
    Component { id: tags; TagsScreen {} }
    // AI Lists, the blacklist, collections, a period and an instrument are read from their files on their routes: the window does not
    // compile them at start (ADR-018), and AI Lists exists only while its plugin runs.
    Component { id: loadedScreen; Loader { readonly property int routeId: host.routeIdOf(parent); readonly property string routeKey: host.routeKeyOf(parent); readonly property var scrollView: item ? item.scrollView : null; readonly property string scrollScope: item?.scrollScope || ""; source: ({ slopLists: "qrc:/qt/qml/app/chilpa/slop/lists/qml/Screens/SlopListsScreen.qml", blacklist: "qrc:/qt/qml/app/chilpa/blacklist/qml/Screens/BlacklistScreen.qml", smartPlaylist: "qrc:/qt/qml/app/chilpa/smart/lists/qml/Screens/SmartPlaylistScreen.qml", collections: "qrc:/qt/qml/app/chilpa/mixtapes/qml/Screens/MixtapesScreen.qml", collection: "qrc:/qt/qml/app/chilpa/mixtapes/qml/Screens/MixtapeScreen.qml", moods: "qrc:/qt/qml/app/chilpa/sonic/qml/Screens/MoodsScreen.qml", mood: "qrc:/qt/qml/app/chilpa/sonic/qml/Screens/MoodScreen.qml", periods: "qrc:/qt/qml/app/chilpa/repertoire/qml/Screens/PeriodsScreen.qml", instruments: "qrc:/qt/qml/app/chilpa/repertoire/qml/Screens/InstrumentsScreen.qml" })[(parent?.pageRoute || "").split("\u001f")[1]] || "" } }
    Component { id: listening; ListeningPage { page: parent?.pageRoute || ""; routeKey: host.routeKeyOf(parent) } }
    Component { id: source; SourceScreen { routeKey: host.routeKeyOf(parent) } }
    Component { id: mediaSource; MediaSourceScreen { routeKey: host.routeKeyOf(parent) } }
    Component { id: mediaDetail; MediaDetailScreen { key: host.routeKeyOf(parent) } }
    Component { id: nativeSource; NativeSourceHost { source: host.routeKeyOf(parent); presentation: host.music; scrollMemory: parent?.scroll || null } }
    Component { id: sourceEntry; SourceEntryScreen { key: host.routeKeyOf(parent) } }
    Component { id: pending; PendingScreen {} }

    // The one add-to-playlist picker; the menus only ask for it.
    PlaylistGive { anchors.fill: parent }
    AnalysisOffer {}
    // The one tag editor, the one of smart playlists and the one of covers; the menus only ask for them.
    TagEditorHost {}
    Repeater { model: ["smart/lists/qml/Patterns/SmartListsHost.qml", "cover/maker/qml/Patterns/CoverMakerHost.qml", "sonic/qml/Patterns/MoodsConsentHost.qml"]; Loader { required property string modelData; source: "qrc:/qt/qml/app/chilpa/" + modelData } }
}
