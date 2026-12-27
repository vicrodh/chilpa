import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// What a collection's rows have room for, and where: the titles over them and
// each row read the same.
QtObject {
    id: columns
    property real width: 0
    readonly property real gap: Metrics.gap12
    // The least the title keeps before a column goes.
    readonly property real least: Metrics.playlistModalWidth / 2 // derived: half a modal reads as two words
    // As wide as the longest thing an item can be is in the window's language.
    readonly property FontMetrics letters: FontMetrics { font.pointSize: Type.meta }
    readonly property real kind: ["Album", "Track", "Playlist", "Smart playlist"].reduce((most, name) => Math.max(most, Math.ceil(letters.advanceWidth(I18n.tr(name, I18n.rev)))), Metrics.colKind)
    readonly property var all: [
        { name: "kind", width: kind, text: I18n.tr("Type", I18n.rev) },
        { name: "source", width: Metrics.colSource, text: I18n.tr("Source", I18n.rev) },
        { name: "quality", width: Metrics.colQualityWide, text: I18n.tr("Quality", I18n.rev) },
        { name: "tracks", width: Metrics.colYear, text: I18n.tr("Tracks", I18n.rev), last: true },
        { name: "year", width: Metrics.colYear, text: I18n.tr("Year", I18n.rev), last: true }
    ]
    // The number and the cover before the title, and the menu at the end.
    readonly property real lead: Metrics.gap12 + Metrics.colYear / 2 + gap + Metrics.artRow + gap // derived: a number of four digits is half a year's column
    readonly property real tail: gap + Metrics.button32 + Metrics.gap8
    readonly property var shown: {
        let left = all
        for (const name of ["quality", "kind", "year", "tracks", "source"]) {
            if (titleRoom(left) >= least) break
            left = left.filter(column => column.name !== name)
        }
        return left
    }
    readonly property real title: Math.max(0, titleRoom(shown))
    readonly property var places: {
        const found = {}
        let x = lead + title
        for (const column of shown) { x += gap; found[column.name] = x; x += column.width }
        return found
    }
    function titleRoom(those) { return width - lead - tail - those.reduce((sum, column) => sum + column.width + gap, 0) }
    function widthOf(name) { return all.find(column => column.name === name).width }
}
