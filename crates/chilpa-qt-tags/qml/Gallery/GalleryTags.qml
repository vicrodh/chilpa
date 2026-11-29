import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Theme"
import "../Components"
import "../Patterns"

// The tags screen's pieces with made-up tags: the chips, the record's line,
// the cloud picked and not, View all, the pick bar, the lists, the
// suggestions card with and without the analyzer, the review, and the two
// dialogs.
TitledFlow {
    id: gallery
    title: "Tags"
    readonly property var words: [
        { id: 1, label: "Night", name: "Night", group: "mine", uses: 312, value: 312, picked: false },
        { id: 2, label: "Night drive", name: "Night drive", group: "occasion", uses: 148, value: 148, picked: false },
        { id: 3, label: "Relaxed", name: "Relaxed", group: "mood", uses: 212, value: 212, picked: false },
        { id: 4, label: "Shoegaze", name: "Shoegaze", group: "style", uses: 44, value: 44, picked: false },
        { id: 5, label: "Dinner with friends", name: "Dinner with friends", group: "occasion", uses: 210, value: 210, picked: false },
        { id: 6, label: "Guitar", name: "Guitar", group: "mine", uses: 133, value: 133, picked: false }
    ]
    readonly property var picked: words.map(word => Object.assign({}, word, { picked: word.id === 1, value: word.id === 1 ? 312 : word.id === 5 ? 0 : Math.round(word.uses / 2) })) // derived: half shared
    readonly property var groups: [
        { key: "mood.relaxed", label: "Relaxed", group: "mood", reason: "mood", count: 18, tracks: [{ id: 1, title: "Angel", artist: "Massive Attack", score: 0.9 }, { id: 2, title: "Roads", artist: "Portishead", score: 0.8 }] },
        { key: "tag:2", label: "Night drive", group: "occasion", reason: "similar", count: 6, tracks: [{ id: 3, title: "Nightcall", artist: "Kavinsky", score: 0.95 }] }
    ]

    Row {
        spacing: Metrics.gap8
        TagChip { label: "Night"; group: "mine" }
        TagChip { label: "Night drive"; group: "occasion"; detail: "1 of 3" }
        TagChip { label: "Relaxed"; suggestion: true }
        TagChip { label: "From its record"; group: "style"; removable: false }
    }
    TagLine { width: Metrics.settingsMaxWidth; albumId: 1 }
    TagCloud { width: Metrics.settingsMaxWidth; height: TagsTheme.cloudMin; tags: gallery.words }
    TagCloud { width: Metrics.settingsMaxWidth; height: TagsTheme.cloudMin; tags: gallery.picked; tint: true }
    TagBars { width: Metrics.settingsMaxWidth; tags: gallery.picked }
    TagPickBar { width: Metrics.settingsMaxWidth; picked: [gallery.words[0]]; count: 81; length: "5 h 08 min" }
    OccasionShelf { width: Metrics.settingsMaxWidth; lists: [{ playlist: 1, name: "Late drive", count: 81 }, { playlist: 2, name: "Slow Sunday", count: 96 }] }
    Row {
        spacing: Metrics.gap16
        TagSuggestionsCard { width: TagsTheme.reviewSide; groups: gallery.groups; mood: "ready" }
        TagSuggestionsCard { width: TagsTheme.reviewSide; groups: []; mood: "absent" }
        TagSuggestionsCard { width: TagsTheme.reviewSide; groups: []; mood: "setup" }
    }
    TagReview { width: Metrics.settingsMaxWidth; groups: gallery.groups }
    Row {
        spacing: Metrics.gap8
        PillButton { text: "Tag editor"; onClicked: editor.show("tracks", "[]", true) }
        PillButton { text: "Occasion list"; onClicked: builder.show(null, []) }
    }
    TagEditor { id: editor }
    OccasionBuilder { id: builder }
}
