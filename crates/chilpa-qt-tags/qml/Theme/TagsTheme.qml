pragma Singleton
import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// The tags screen's own values. The groups' colors are the Kelly palette's
// the work marks use; a dot beside a tag says its group, and Mine
// follows the text. The cloud takes at most a third of the window's height
// and the rest of the tags are in View all.
QtObject {
    readonly property color mood: Theme.workMarks[2].bg
    readonly property color style: Theme.workMarks[4].bg
    readonly property color occasion: Theme.workMarks[8].bg
    function of(group) {
        return group === "mood" ? mood : group === "style" ? style : group === "occasion" ? occasion : Theme.color.textPrimary
    }

    readonly property real cloudShare: 0.3333
    // The size a word is measured at, once, to scale to any other.
    readonly property int measure: 100
    readonly property int cloudMin: 160
    readonly property real faded: 0.28
    readonly property int dot: 7
    readonly property int bar: 2
    readonly property int barRow: 40
    // The least a card may be, so two fit in the narrowest window.
    readonly property int card: 148
    // A column of View all.
    readonly property int barLeast: 200
    // An idea on a line: its covers, the line, the least of its words before
    // the answer goes under them, and the least of a column of them.
    readonly property int ideaArt: 44
    readonly property int ideaRow: 60
    readonly property int ideaWords: 150
    readonly property int ideaLeast: 340
    // From this width the ideas go beside the lists, which keep this much.
    readonly property int asideFrom: 816
    readonly property real listsShare: 0.6
    // Under this width a button of the head is its icon alone.
    readonly property int narrow: 640
    readonly property int findLeast: 120
    // The explanation, as wide as it reads well.
    readonly property int reading: 600
    readonly property real leading: 1.5
    readonly property int editorWide: 420
    readonly property int builderWide: 600
    readonly property int matches: 5
    // What the menu offers to look for in the builder.
    readonly property var hours: [0, 1, 2, 3, 4, 6]
    readonly property var perArtist: [0, 1, 2, 3, 5]
}
