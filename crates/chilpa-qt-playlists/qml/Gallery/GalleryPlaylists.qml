import QtQuick
import app.chilpa.playlists
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"
import "../Patterns"

// The playlists' pieces: the manager's cards, the picker's list, its "Already
// in" column and its question about repeats, the picker itself, the note
// under a name a source may cut, the export, and the importer's steps.
Item {
    id: gallery
    implicitWidth: pieces.implicitWidth + Metrics.contentX * 2 // derived: the samples and their margins
    implicitHeight: pieces.implicitHeight + Metrics.contentX * 2 // derived: the samples and their margins

    readonly property var ours: ({ playlist: { id: 1, name: "Evening music", track_count: 12 }, icon: "chilpa", accepts: true, same_source: true, exact: 2, similar: 0 })
    readonly property var theirs: ({ playlist: { id: -4, name: "Road trip", track_count: 30 }, icon: "", accepts: true, same_source: false, exact: 0, similar: 0 })

    QtObject {
        id: playlistManager
        function open(index) {}
        function moveCustom(index, by) {}
        function folderIds() { return [] }
        function folderNames() { return [] }
        function setVisible(id, visible) {}
        function moveToFolder(id, folder) {}
        function removeFolder(id) {}
        function folderColor(name) { return Theme.color.accent }
    }
    PlaylistPickerModal {}
    CoverField { width: Metrics.playlistModalWidth; playlistId: 1 }
    PlaylistGive {}
    ListView { id: droppable; width: Metrics.sidebarWidth; height: Metrics.rowRich }
    SidebarPlaylistDrop { anchors.fill: droppable; rows: droppable }
    PlaylistsFlyout {}
    SidebarPlaylistsHead { width: Metrics.sidebarWidth }
    PlaylistTree { id: playlistTree }
    PlaylistExport {}
    SidebarMixtapes { width: Metrics.sidebarWidth; room: Metrics.panesHeight }
    SidebarSmartLists { width: Metrics.sidebarWidth; room: Metrics.panesHeight }

    Column {
        id: pieces
        x: Metrics.contentX
        y: Metrics.contentX
        spacing: Metrics.gap16
        Text {
            text: "Playlist tree rows: " + playlistTree.rows({playlists:[gallery.ours.playlist, gallery.theirs.playlist]}, "name", true, "", {}).length
            font.pointSize: Type.body; color: Theme.color.textPrimary
        }
        Row {
            spacing: Metrics.gap8
            PillButton { text: "Add to playlist modal"; onClicked: AddToPlaylist.show("[1,2,3]") }
            PillButton { text: "New playlist modal"; onClicked: AddToPlaylist.show("[]") }
        }
        Row {
            spacing: Metrics.gap12
            PlaylistSortButton { playlistId: 1 }
            Column {
                width: Metrics.confirmWidth
                PlaylistManagerRow { width: parent.width; index: 0; rowKind: 1; entryId: 1; name: "Road music"; artwork: ""; colorName: "warning"; tracks: 4; local: true; source: ""; sourceName: ""; unsent: false; manager: playlistManager }
                PlaylistManagerRow { width: parent.width; index: 1; rowKind: 0; entryId: 2; name: "Late Night"; artwork: ""; colorName: ""; tracks: 0; local: false; source: "demo"; sourceName: "Example source"; unsent: true; manager: playlistManager }
            }
            PlaylistManagerActions { manager: playlistManager }
            PlaylistManagerTools { width: Metrics.settingsMaxWidth; sources: ["local", "demo"] }
            PlaylistSourcesPopup { sources: ["local", "demo"]; labelOf: id => id }
        }
        Row {
            spacing: Metrics.gap16
            PlaylistChoiceList { width: Metrics.playlistPickerWidth - Metrics.playlistAlreadyIn - Metrics.modalInsets; rows: [gallery.theirs]; lastUsed: gallery.ours }
            PlaylistAlreadyIn { width: Metrics.playlistAlreadyIn; rows: [gallery.ours]; trackCount: 3 }
        }
        // The importer whole, with this profile's plugins.
        PlaylistImportView { width: Metrics.settingsMaxWidth; height: Metrics.panesHeight }
        PlaylistHeader { width: Metrics.settingsMaxWidth; name: "Evening music"; sourceName: "Local"; meta: "12 tracks · 48 min"; description: "What plays after dinner."; markKey: "1"; canSelect: true }
        PlaylistTargetRow { width: Metrics.playlistModalWidth; target: gallery.ours }
        PlaylistRepeats { width: Metrics.playlistModalWidth; height: Metrics.playlistModalHeight / 3; repeated: 2; trackCount: 3 } // derived: a third of a modal
        ImportOriginStep {
            width: Metrics.confirmWidth; reading: true
            inputs: [{id: "url", name: "Playlist link", hint: "A public playlist link", kind: "text"}, {id: "file", name: "Playlist file", kind: "file"},
                {id: "station", name: "Stations", kind: "station", choices: [{id: 0, name: "Library"}, {id: 1, name: "Mix"}]}]
        }
        ImportDestinationRow { width: Metrics.confirmWidth; title: "Chilpa playlist"; detail: "Best quality from any connected source, kept in Chilpa"; sourceInfo: ({chilpa: true}); checked: true }
        ImportDestinationRow { width: Metrics.confirmWidth; title: "Your library"; detail: "Only songs already in your library"; sourceInfo: ({local: true}) }
        ImportDestinationsStep {
            width: Metrics.confirmWidth; height: Metrics.playlistModalHeight; selected: ["mixed", "demo"]
            status: ({phase: "preview", preview: {name: "Evening music", description: "Shared by a friend", total: 42}, settings: {}})
            sources: [{id: "demo", name: "Example source", writable: true}]
            places: ({mixed: {name: "Chilpa playlist", detail: "Best quality from any connected source, kept in Chilpa", info: {chilpa: true}},
                local: {name: "Your library", detail: "Only songs already in your library", info: {local: true}},
                demo: {name: "Example source", detail: "Playlist in your Example source account", info: {icon: ""}, writable: true}})
        }
        ImportReviewRow { width: Metrics.confirmWidth; number: 1; original: ({title: "Song", artist: "Band"}); match: ({title: "Song", version: "2011 Remaster", confidence: 0.98}); sourceInfo: ({chilpa: true}); quality: "FLAC · 24 bit · 96 kHz"; optionCount: 3 }
        ImportReviewRow { width: Metrics.confirmWidth; number: 4; original: ({title: "Theme", artist: "", uploader: "A fan"}) }
        ImportReviewRow { width: Metrics.confirmWidth; rowIndex: 1; number: 2; original: ({title: "Lost", artist: "Band"}) }
        ImportReviewRow { width: Metrics.confirmWidth; number: 3; original: ({title: "Late", artist: "Band"}); problem: "Example source did not answer"; problemDetail: "the plugin is not running" }
        ImportReviewStep {
            width: Metrics.confirmWidth; height: Metrics.playlistModalHeight
            places: ({mixed: {name: "Chilpa playlist", info: {chilpa: true}}, demo: {name: "Example source", info: {icon: ""}}})
            status: ({phase: "matching", targets: ["mixed"], completed: 1, total_work: 2, current: "Band — Lost", row_count: 1,
                counts: {all: 1, found: 1, options: 1, not_found: 0, error: 0},
                rows: [{index: 1, original: {title: "Song", artist: "Band"}, errors: {}, matches: {mixed: {source: "demo", title: "Song", quality: {codec: "flac", bits: 16, rate: 44100}, confidence: 0.95}},
                    alternatives: {mixed: [{source: "demo", ref: "d:2", title: "Song (Live)", version: "Live", confidence: 0.9}]}}]})
        }
        PlaylistNameNote { width: Metrics.confirmWidth; name: "Road trip 🚗" }
        PlaylistCreatePane { width: Metrics.playlistModalWidth; height: Metrics.playlistModalHeight; notice: "A source is currently unavailable." }
        ImportResultCard { width: Metrics.confirmWidth; name: "Chilpa playlist"; sourceInfo: ({chilpa: true}); output: ({written: 40, unmatched: 2, duplicates: 0, error: "", parts: [{ref: "1", title: "Evening music"}]}) }
        ImportResultCard { width: Metrics.confirmWidth; name: "Example source"; output: ({written: 10, unmatched: 0, duplicates: 1, error: "The account refused the playlist.", parts: []}) }
        ImportSummaryStep {
            width: Metrics.confirmWidth; height: Metrics.playlistModalHeight; missingShown: true
            places: ({mixed: {name: "Chilpa playlist", info: {chilpa: true}}})
            status: ({phase: "done", row_count: 1, rows: [{index: 2, original: {title: "Lost", artist: "Band"}, matches: {}, errors: {}}],
                outputs: [{target: "mixed", written: 1, unmatched: 1, duplicates: 0, error: "", parts: [{ref: "1", title: "Evening music"}]}]})
        }
    }
}
