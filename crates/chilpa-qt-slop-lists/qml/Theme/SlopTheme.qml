pragma Singleton
import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// The AI Lists screen's own values. The modes' bounds come from the plugin
// (`options.modes`); these are what the screen starts with before it
// answers, and the steps of the counter. Each row's origin has a color of
// the Kelly palette the work marks use.
QtObject {
    readonly property int promptLimit: 500
    readonly property var bounds: ({ playlist: [10, 200], songs: [5, 30], albums: [3, 24] })
    readonly property var steps: ({ playlist: 10, songs: 5, albums: 3 })
    readonly property var starts: ({ playlist: 50, songs: 10, albums: 12 })
    readonly property int column: 760
    readonly property int side: 320
    readonly property int modelSelect: 320
    readonly property int counter: 96
    readonly property int number: 36
    readonly property int origin: 150
    readonly property int quality: 96
    readonly property int bar: 4
    readonly property int dot: 7
    readonly property int stepMark: 18
    readonly property int cover: Metrics.artRecord
    readonly property int recentShown: 6
    // How many requests Recent shows before it scrolls.
    readonly property int recentRows: 6
    // Bytes of compact text a model reads per token, for the cost shown.
    readonly property int bytesPerToken: 3
    // DSD's rates are multiples of 44.1 kHz: 2.8224 MHz is DSD64.
    readonly property int dsdRate: 2822400
    readonly property int dsdBase: 44100
    readonly property color model: Theme.workMarks[2].bg
    readonly property color replacement: Theme.workMarks[4].bg
    readonly property color similar: Theme.workMarks[8].bg
    readonly property color library: Theme.workMarks[6].bg
    readonly property color plugin: Theme.workMarks[10].bg
    readonly property color catalog: Theme.workMarks[3].bg
    readonly property color refine: Theme.workMarks[9].bg
    function of(origin) {
        return origin === "replacement" ? replacement : origin === "similar" ? similar
            : origin === "library" ? library : origin === "plugin" ? plugin
            : origin === "catalog" ? catalog : origin === "refine" ? refine : model
    }
}
