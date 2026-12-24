import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Components"
import "../Patterns"

// The rows of the periods and instruments pages.
Item {
    id: gallery
    implicitWidth: Metrics.settingsMaxWidth
    implicitHeight: samples.implicitHeight + Metrics.contentHorizontalMargins

    Column {
        id: samples
        x: Metrics.contentX; y: Metrics.contentX
        width: gallery.width - Metrics.contentHorizontalMargins
        spacing: Metrics.gap12
        SectionHeader { width: parent.width; title: "A period"; link: "Explore" }
        Row {
            Repeater {
                model: [{ name: "Example Composer", years: "1685–1750" }, { name: "Someone with a Name on Two Lines", years: "1756–1791" }, { name: "Without Years" }]
                ComposerCell { required property var modelData; width: Metrics.discoveryEntryWidth - Metrics.contentX; height: Metrics.rowRecord; entry: modelData; activeImages: false }
            }
        }
        // A page with nothing to show.
        RepertoirePage { width: parent.width; height: Metrics.discoveryHeroHeight; title: "Periods"; glyph: SourceGlyphs.periods; emptyTitle: "No composers with a known period"; emptyText: "They appear here when there are."; sample: ({ sections: [] }) }
        SectionHeader { width: parent.width; title: "An instrument"; link: "Explore" }
        Repeater {
            model: [{ name: "Suite No. 1 in G major", composers: ["Example Composer"] }, { name: "Sonata for Violin and Piano No. 9 in A major, with a title long enough for a second line of the row", composers: ["Example Composer"] }]
            WorkCell { required property var modelData; width: Metrics.discoveryEntryWidth; height: Metrics.rowRich; entry: modelData }
        }
    }
}
