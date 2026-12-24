import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Components"
import "../Patterns"

// The people who play the library's classical works: conductors, soloists,
// orchestras, choirs and ensembles, the most recorded first. "Explore"
// opens the list that has everyone of that kind.
RepertoirePage {
    id: performers
    kind: "performers"
    rowsOf: "people"
    title: I18n.tr("Performers", I18n.rev)
    glyph: SourceGlyphs.musicArtist
    emptyTitle: I18n.tr("No performers of classical works yet", I18n.rev)
    emptyText: I18n.tr("When your classical recordings credit a conductor, a soloist or an orchestra, they appear here.", I18n.rev)
    // Soloists of one instrument say above it what they are.
    readonly property bool apart: sections.some(section => section.over)
    readonly property real above: apart ? Metrics.gap20 : 0
    headingHeight: above + Metrics.shelfHeader
    cellWidth: Metrics.sceneCardWidth
    columnsMost: 4

    heading: Item {
        id: said
        readonly property var section: parent.section
        Text {
            objectName: "performersOver"
            height: performers.above
            verticalAlignment: Text.AlignVCenter
            text: said.section.over || ""
            textFormat: Text.PlainText
            font.pointSize: Type.small
            font.weight: Type.semibold
            color: Theme.color.textSecondary
        }
        SectionHeader {
            objectName: "performersHeading"
            y: performers.above
            width: parent.width
            title: said.section.name
            link: I18n.tr("Explore", I18n.rev)
            onLinkClicked: said.section.key ? Navigation.goKey(said.section.list, said.section.key) : Navigation.go(said.section.list, 0)
        }
    }
    cell: ComposerCell {
        objectName: "performer:" + (entry.name || "")
        entry: parent?.entry || ({})
        detail: I18n.trCount("{} recording", "{} recordings", entry.recordings || 0, I18n.rev)
        activeImages: parent?.near || false
        onClicked: Navigation.goKey(parent.parent.section.list, JSON.stringify({ kind: entry.kind, name: entry.name }))
    }
}
