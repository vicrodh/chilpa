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
    readonly property int card: 148
    readonly property int listArt: 132
    readonly property int editorWide: 420
    readonly property int builderWide: 600
    readonly property int reviewSide: 260
    readonly property int matches: 5
    // What the menu offers to look for in the builder.
    readonly property var hours: [0, 1, 2, 3, 4, 6]
    readonly property var perArtist: [0, 1, 2, 3, 5]
}
