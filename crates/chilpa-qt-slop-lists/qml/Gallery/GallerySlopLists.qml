import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Theme"
import "../Components"
import "../Patterns"

// The AI Lists screen's pieces with a made-up request: the panel, Recent,
// a request under way, the pause when the library falls short, the review,
// the recommendations, a refusal and an error, and the connect sheet.
TitledFlow {
    id: gallery
    title: "AI Lists"
    readonly property var options: ({ connected: true, provider: "anthropic", provider_name: "Anthropic", model: "claude-opus-5-5",
        modes: { playlist: [10, 200], songs: [5, 30], albums: [3, 24] } })
    readonly property var run: ({ mode: "playlist", count: 100, from: { kind: "library" }, prompt: "The 100 metal hits of the 80s", title: "80s Metal Hits", model: "claude-opus-5-5" })
    readonly property var rows: [
        { title: "Master of Puppets", artist: "Band", album: "Record", year: 1986, origin: "model", source: "local", quality: { codec: "flac", bits: 24, rate: 96000 }, duration_ms: 515000 },
        { title: "Holy Diver", artist: "Singer", album: "Holy Diver", year: 1983, origin: "replacement", source: "local", from_label: "Home Server", quality: { codec: "flac", bits: 16, rate: 44100 }, duration_ms: 351000 },
        { title: "Run to the Hills", artist: "Group", album: "Beast", year: 1982, origin: "similar", like: "1", source: "local", quality: { codec: "mp3" }, duration_ms: 233000 }
    ]
    readonly property var steps: [
        { kind: "ask", n: 1, asked: 250, found: 0, in: 1840, out: 6830, ms: 9200, done: true, scope: { genres: ["heavy metal", "thrash"], from: 1980, to: 1989 } },
        { kind: "match", n: 1, asked: 250, found: 74, in: 0, out: 0, ms: 600, done: true },
        { kind: "round", n: 1, asked: 176, found: 14, in: 2904, out: 3120, ms: 5100, done: false }
    ]

    SlopHead { width: SlopTheme.column + SlopTheme.side; doc: ({ options: { connected: true, model: "claude-opus-5-5", models: ["claude-opus-5-5", "claude-sonnet-5-5"] }, error: "" }); choosing: true; back: true }
    AskPanel { width: SlopTheme.column; options: gallery.options; sources: [{ id: "a", name: "Cloud" }] }
    RecentList { width: SlopTheme.side; sources: [{ id: "a", name: "Cloud" }]; entries: [{ id: "1", title: "80s Metal Hits", mode: "playlist", count: 100, from: { kind: "sources", sources: ["a"], library: true }, prompt: "The 100 metal hits of the 80s", outcome: "saved", created_at: 1796003924 }] }
    WorkingPanel { width: SlopTheme.column; job: ({ phase: "replacing", run: gallery.run, steps: gallery.steps, rows: gallery.rows }) }
    ShortCard { width: SlopTheme.column; gap: ({ have: 41, want: 100, options: [{ key: "fill", via: "model", tokens: 5700 }, { key: "plugins" }, { key: "keep" }, { key: "stop" }] }) }
    ReviewPanel { width: SlopTheme.column; job: ({ phase: "review", run: gallery.run, rows: gallery.rows, missing: [{ title: "Gone", artist: "Nobody" }], totals: { in: 16410, out: 10280 } }) }
    RecommendView { width: SlopTheme.column; job: ({ phase: "review", run: Object.assign({}, gallery.run, { mode: "songs" }), rows: gallery.rows.map(row => Object.assign({ why: "Same scene, slower." }, row)), missing: [] }) }
    StatesCard { width: SlopTheme.column; job: ({ phase: "refused", run: gallery.run, refusal: { suggestion: "20 live songs" } }) }
    StatesCard { width: SlopTheme.column; provider: "Anthropic"; job: ({ phase: "error", run: gallery.run, error: { kind: "limit", retry_after_s: 40 } }) }
    ConnectSheet { width: SlopTheme.column; options: ({ connected: false }) }
    ListFooter { width: SlopTheme.column + SlopTheme.side; folder: "AI Lists"; job: ({ phase: "review", run: Object.assign({ corrections: ["no ballads"] }, gallery.run), rows: gallery.rows }) }
    RefineBox { width: SlopTheme.column; corrections: ["no ballads", "only the 80s"]; notice: "The model only changes the list." }
    PillButton { text: "Create playlist…"; onClicked: saveDialog.ask("80s Metal Hits", "The 100 metal hits of the 80s") }
    SaveDialog { id: saveDialog; folder: "AI Lists" }
}
