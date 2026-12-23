import "qrc:/qt/qml/app/chilpa/playlists/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/sources/qml/Components"
import "qrc:/qt/qml/app/chilpa/sources/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/servers/qml/Patterns"
import QtQuick
import app.chilpa
import "qrc:/qt/qml/app/chilpa/playlists/qml/Components"
import app.chilpa.kit
import app.chilpa.controls
import "qrc:/qt/qml/app/chilpa/controls/qml/Patterns" as QueueTools
import "qrc:/qt/qml/app/chilpa/controls/qml/Primitives" as Driving
import "qrc:/qt/qml/app/chilpa/player/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "qrc:/qt/qml/app/chilpa/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/stats/qml/Patterns" as AnalysisUi
import "qrc:/qt/qml/app/chilpa/folders/qml/Components" as FolderPieces
import "qrc:/qt/qml/app/chilpa/folders/qml/Patterns" as FolderParts

TitledFlow {
    id: section
    title: "Patterns"

    Driving.NavigationTasks {}
    TrackListModel { id: playlistTracks; kind: "mostPlayed"; limit: 3 }
    PlaylistEditDialog { id: playlistEditor }
    PlaylistFolderDialog { id: folderEditor }
    SidebarPlaylistActions { id: playlistActions; sidebar: sampleSidebar }
    ServerWizard { id: serverSetup }
    QueueTools.SettingsFocus { section: "gallery"; viewport: null; model: null; highlight: null }
    AnalysisUi.AnalysisInventoryDialog { id: inventoryPreview }
    CastPicker { id: castPreview; preview: true }
    CastAddress { id: castAddressPreview }
    StorageSettingsActions { current: false; visible: false }
    AlbumRecommendations { width: section.width; albumId: 0; shelves: [] }

    QueueTools.QueueMergeDialog { document: ({selected: "1", tabs: [{id:"1", name:"First", count:12}, {id:"2", name:"Second", count:8}]}) }
    SystemControls {}
    NavMenu {}
    TabStrip { room: Metrics.sidebarWidth }
    Sidebar { width: Metrics.sidebarWidth; height: Metrics.panesHeight }
    SidebarPlaylists { id: sampleSidebar; width: Metrics.sidebarWidth; height: Metrics.panesHeight }
    QueueTools.RightPanel { width: Metrics.rightPanel; height: Metrics.queueMin * 3 } // derived: room for both and the divider
    Row {
        spacing: Metrics.gridGap
        QueueTools.QueuePanel { width: Metrics.rightPanel; height: Metrics.queueMin }
        QueueTools.LyricsPanel { width: Metrics.rightPanel; height: Metrics.queueMin }
        QueueTools.LyricsOptions {}
    }
    Column {
        width: section.width - Metrics.sidebarWidth - Metrics.gridGap
        spacing: Metrics.gap12
        TabBar { width: parent.width }
        PlayerBar { width: parent.width }
        QueueTools.ListenBuffers { width: parent.width; document: ({ selected: "1", tabs: [{id: "1", name: "Jazz", count: 12, playing: true}, {id: "2", name: "Later", count: 8, playing: false}] }) }
        PlayerLcd { width: parent.width / 2 } // derived: half the section
        QualityTooltip {}
        SearchModel { id: sample; text: "mora" }
        SearchFlyout { search: sample }
        SearchBox { width: Metrics.screenSearch; active: false }
        PlaybackOptions {}
        SelectionBar {}
        PlaylistSelectionBar { width: implicitWidth; model: playlistTracks; playlistName: "Gallery playlist" }
        Row {
            spacing: Metrics.gap8
            PillButton { text: "Sidebar playlist menu"; onClicked: playlistActions.head(0, height) }
            PillButton { text: "Folder modal"; onClicked: folderEditor.show(0, "", "accent") }
            PillButton { text: "Edit playlist modal"; enabled: false; onClicked: playlistEditor.show(0) }
            PillButton { text: I18n.tr("Play on", I18n.rev); onClicked: castPreview.show(this) }
            PillButton { text: "Player address modal"; onClicked: castAddressPreview.open() }
            PillButton { text: "Add server modal"; onClicked: serverSetup.open() }
            PillButton { text: "Analysis inventory"; onClicked: inventoryPreview.show() }
            PillButton { text: "Removed albums"; onClicked: removedAlbums.open(); FolderPieces.RemovedAlbumsDialog { id: removedAlbums } }
        }
        Toast { visible: true; message: "Playback failed" }
        FolderParts.RemovedAlbumsHost {}
        Row {
            spacing: Metrics.gap12
            PillButton {
                text: contentPreview.active ? "Unload content" : "Load content"
                onClicked: contentPreview.replace(sampleContent, !contentPreview.active)
            }
            RetiringLoader {
                id: contentPreview
                width: Metrics.sidebarWidth; height: Metrics.settingsRow
                onVisibleChanged: if (!visible) replace(null, false)
            }
            Component { id: sampleContent; Text { text: "Loaded content"; color: Theme.color.textPrimary } }
        }
        PageTransition {
            width: Metrics.sidebarWidth
            height: Metrics.settingsRow
            sourceComponent: Component {
                Rectangle { color: Theme.color.surfacePanel; radius: Metrics.radiusControl }
            }
        }
    }
}
