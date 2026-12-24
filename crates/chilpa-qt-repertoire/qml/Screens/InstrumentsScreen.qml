import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Components"
import "../Patterns"

// The library's works under the instruments they are for. An instrument
// that shows only some of its works has "Explore", which opens it whole.
RepertoirePage {
    id: instruments
    // The instrument opened, from the page's route; a tab of Compositions has none.
    only: parent?.routeKey || ""
    kind: "instruments"
    rowsOf: "works"
    title: I18n.tr("Instruments", I18n.rev)
    glyph: SourceGlyphs.instruments
    emptyTitle: I18n.tr("No works for an instrument yet", I18n.rev)
    emptyText: I18n.tr("When your library has classical works that say what they are for, such as a cello suite, they appear here under each instrument.", I18n.rev)
    wholeDetail: opened.id ? I18n.trCount("{} work", "{} works", opened.total || 0, I18n.rev) : ""
    cellHeight: Metrics.rowRich

    heading: SectionHeader {
        readonly property var section: parent.section
        objectName: "instrumentHeading"
        title: section.name
        link: section.total > section.works.length ? I18n.tr("Explore", I18n.rev) : ""
        onLinkClicked: Navigation.goKey("instruments", section.id)
    }
    cell: WorkCell {
        readonly property string key: JSON.stringify({ kind: "work", name: entry.name, work: entry.work, composers: entry.composers })
        objectName: "work:" + (entry.name || "")
        entry: parent?.entry || ({})
        onPlayed: instruments.pageModel.play(key)
        onOpened: Navigation.goKey("compositions", key)
    }
}
