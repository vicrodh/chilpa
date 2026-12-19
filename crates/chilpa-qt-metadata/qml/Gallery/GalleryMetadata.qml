import QtQuick
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "../Components"
import "../Patterns"

// The metadata editor's pieces, fed a view shaped like the facade's, with
// a field in each state: changed, mixed, laid over by a sidecar, invalid.
TitledFlow {
    id: section
    title: "Metadata editor"
    BatchPreviewRow { width:Metrics.settingsMaxWidth; entry:({key:"1:1",path:"Album/01.flac",title:"Track",artist:"Artist",album:"Album",selected:true,changes:[{field:"genres",before:["Power Metal"],after:["Power Metal","Symphonic Metal"]}]}) }
    BatchProgress { width:Metrics.settingsMaxWidth; progress:({operationId:1,phase:"saving",completed:7,total:20,totalKnown:true,saved:6,failed:1}) }
    BatchPatch { width:Metrics.metadataColumnMin; selected:4; fields:[{key:"genres",label:"Genres",type:"list",operations:["keep","set","clear","append_unique","remove_values"]}] }
    BatchSelection { width:Metrics.metadataColumnMin }
    BatchPreview { width:Metrics.settingsMaxWidth; height:Metrics.queueMin; batch:({count:0,busy:false}) }
    BatchGroupRow { width:Metrics.settingsMaxWidth; entry:({key:"1:g1",title:"Album",artist:"Artist",tracks:12,selected:12,lookup:{allowed:true}}) }
    BatchGrouping { width:Metrics.metadataColumnMin; groups:[{key:"1:g1",title:"Album",artist:"Artist",discs:[{number:1,tracks:12}]}] }
    BatchLookup { width:Metrics.metadataColumnMin }
    BatchProposal { width:Metrics.metadataColumnMin }

    function field(name, value, extra) {
        return Object.assign({ name: name, value: value, mixed: false, dirty: false, overridden: false, editable: true, invalid: "" }, extra || {})
    }
    readonly property var sample: ({
        state: "ready", album_id: 1, focus: 0, dirty: true, error: "", notice: "12 of 12 tracks match this release",
        album: [field("title", "Nevermind", { dirty: true }), field("album_artist", "Nirvana"), field("compilation", "false"),
                field("date", "1991-09", { invalid: "a date is a year, a year and a month, or a full day: 1984, 1984-09, 1984-09-03" }),
                field("genres", "", { mixed: true }), field("catalog_number", "DGC-24425", { overridden: true })],
        tracks: [{ id: 1, file: "01 Smells Like Teen Spirit.flac", inside_a_disc: false,
                   fields: [field("title", "Smells Like Teen Spirit", { dirty: true }), field("artist_credit", "Nirvana"),
                            field("track_number", "1"), field("disc_number", "1"), field("work", "Nevermind Suite")] },
                 { id: 2, file: "02 In Bloom.flac", inside_a_disc: false,
                   fields: [field("title", "In Bloom"), field("artist_credit", "Nirvana"), field("track_number", "x", { invalid: "a number from 1 to 9999, or nothing" }), field("disc_number", "1")] }],
        cover: { path: "", waiting: true, width: 1400, height: 1400, from: "musicbrainz" },
        save: { mode: "files", files_allowed: true, files_refused: "", id3: "2.4", secondary_layers: false, fill_empty_only: false, done: 0, total: 0 },
        layers: { files: 12, canonical: [{ name: "Vorbis comments", files: 12 }], present: [{ name: "Vorbis comments", files: 12 }, { name: "ID3v2", files: 2 }], conflicting: 2 },
        lookup: { provider: "musicbrainz", engine:"native", searching: false, loading: false, matched: 2,
                  changes:[{key:"album:title",field:"title",label:"Album",current:"Nevermind",proposed:"Nevermind (Remastered)",selected:true},
                    {key:"album:genres",field:"genres",label:"Genres",current:"Alternative Rock",proposed:"Rock",selected:false}],
                  hits: [{ title: "Nevermind", artist: "Nirvana", date: "1991-09-24", country: "US", label: "DGC", catalog_number: "DGC-24425", format: "CD", tracks: 12 },
                         { title: "Nevermind", artist: "Nirvana", date: "2011", country: "XE", label: "Geffen", catalog_number: "", format: "4xCD", tracks: 70 }],
                  release: { title: "Nevermind", date: "1991-09-24", url: "" } },
        artwork: { provider: "musicbrainz", searching: false, loading: false,
                   candidates: [{ index: 0, preview: "", title: "Nevermind", detail: "1991" }, { index: 1, preview: "", title: "Nevermind", detail: "2011" }] }
    })

    MetadataField { width: Metrics.metadataColumnMin; field: section.sample.album[0] }
    MetadataField { width: Metrics.metadataColumnMin; field: section.sample.album[3] }
    MetadataField { width: Metrics.metadataColumnMin; field: section.sample.album[4] }
    MetadataField { width: Metrics.metadataColumnMin; field: section.sample.album[5] }
    MetadataField { width: Metrics.metadataColumnMin; field: section.sample.album[2] }
    MetadataField { width: Metrics.metadataCellMin; cell: true; field: section.sample.album[0] }
    MetadataTrackRow { width: section.width; track: section.sample.tracks[0]; chosen: true }
    MetadataTrackRow { width: section.width; track: section.sample.tracks[1]; rowIndex: 1 }
    ReleaseHitRow { width: Metrics.metadataColumnMin; hit: section.sample.lookup.hits[0]; chosen: true }
    ReleaseHitRow { width: Metrics.metadataColumnMin; hit: section.sample.lookup.hits[1]; rowIndex: 1 }
    MetadataChangeRow { width:Metrics.metadataColumnMin; change:section.sample.lookup.changes[0] }
    MetadataChanges { width:Metrics.metadataColumnMin; changes:section.sample.lookup.changes }
    CoverCandidate { candidate: section.sample.artwork.candidates[0] }
    MetadataHeader { width: section.width; doc: section.sample }
    MetadataTracks { width: section.width * 2 / 3; height: Metrics.metadataDetails * 2; doc: section.sample } // derived: two thirds of the section, room for the rows
    MetadataLookup { width: Metrics.metadataColumnMin; doc: section.sample }
    MetadataArtwork { width: Metrics.metadataColumnMin; doc: section.sample }
    MetadataAlbum { width: Metrics.metadataColumnMin; height: Metrics.metadataDetails * 3; doc: section.sample } // derived: room for the column's fields
    ConfirmDialog {
        id: confirm
        title: "Write into the audio files?"
        message: "Each file is copied, the copy is written and read back, and only then does it replace the original."
        confirmText: "Write into the files"
    }
    PillButton { text: "Confirm dialog"; onClicked: confirm.open() }
    QuotaDialog { id: quota }
    PillButton { text: "Discogs quota dialog"; onClicked: quota.open() }
    MetadataReplace { id: replace; fields: [{ key: "album:title", label: "Album" }, { key: "track:title", label: "Title" }, { key: "album:genres", label: "Genres" }] }
    PillButton { text: "Replace dialog"; onClicked: replace.open() }
    DiscogsSettings { rows: ({refresh: function() {}}) }
    DiscogsQuotaHost {}
}
