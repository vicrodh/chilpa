import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Components"
import "../Patterns"

// The library's composers on a timeline, the newest period first. A period
// that shows only some of them has "Explore", which opens it whole.
RepertoirePage {
    id: periods
    // The period opened, from the page's route; a tab of Composers has none.
    only: parent?.routeKey || ""
    kind: "periods"
    rowsOf: "composers"
    title: I18n.tr("Periods", I18n.rev)
    glyph: SourceGlyphs.periods
    emptyTitle: I18n.tr("No composers with a known period", I18n.rev)
    emptyText: I18n.tr("When your music names composers from the Middle Ages to today, they appear here on a timeline.", I18n.rev)
    wholeDetail: opened.id ? opened.years + " · " + I18n.trCount("{} composer", "{} composers", opened.total || 0, I18n.rev) : ""
    indent: Metrics.blockGap
    headingHeight: Metrics.gap20 + Metrics.shelfHeader
    cellWidth: Metrics.sceneCardWidth
    columnsMost: 4

    heading: Item {
        id: said
        readonly property var section: parent.section
        Text {
            height: Metrics.gap20
            verticalAlignment: Text.AlignVCenter
            text: said.section.years
            textFormat: Text.PlainText
            font.pointSize: Type.small
            font.weight: Type.semibold
            color: Theme.color.textSecondary
        }
        SectionHeader {
            objectName: "periodHeading"
            y: Metrics.gap20
            width: parent.width
            title: said.section.name
            link: said.section.total > said.section.composers.length ? I18n.tr("Explore", I18n.rev) : ""
            onLinkClicked: Navigation.goKey("periods", said.section.id)
        }
    }
    // The line of time: a mark at each period, and the line on to the next.
    backdrop: Item {
        id: time
        readonly property real middle: Metrics.gap20 + Metrics.shelfHeader / 2 // derived: the middle of the period's name
        Rectangle { x: (Metrics.gap12 - width) / 2; y: time.middle; width: Metrics.hairline; height: parent.height - (time.parent.last ? time.middle : 0); color: Theme.color.strokeHairline }
        Rectangle { y: time.middle - height / 2; width: Metrics.gap12; height: width; radius: width / 2; color: Theme.color.accent } // derived: a circle on the line
    }
    cell: ComposerCell {
        objectName: "composer:" + (entry.name || "")
        entry: parent?.entry || ({})
        activeImages: parent?.near || false
        onClicked: Navigation.goKey("composers", JSON.stringify({ kind: "composer", name: entry.name }))
    }
}
