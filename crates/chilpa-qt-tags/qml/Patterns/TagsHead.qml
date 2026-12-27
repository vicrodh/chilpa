import QtQuick
import app.chilpa.kit
import app.chilpa
import app.chilpa.tags
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Theme"
import "../Components"

// The head of the Tags page: how many there are, the search over them, a new
// occasion list and the menu. With no tag it is its title and the menu, which
// brings them from a file.
ScreenHead {
    id: head
    property bool fresh: false
    property int total: 0
    property alias query: find.text
    property bool tint: SettingsModel.kept("ui.tags.tint") === "true"
    // A button is its icon alone.
    readonly property bool narrow: width < TagsTheme.narrow
    signal newList()

    title: I18n.tr("Tags", I18n.rev)
    count: total > 0 && !fresh ? Number(total).toLocaleString(Qt.locale(), "f", 0) : ""
    flexible: find

    SearchField {
        id: find
        objectName: "tagsFind"
        visible: !head.fresh
        width: Math.max(TagsTheme.findLeast, Math.min(Metrics.screenSearch, head.flexibleRoom))
        placeholder: I18n.tr("Find a tag", I18n.rev)
    }
    PagePill {
        objectName: "tagsNewList"
        visible: !head.fresh && !head.narrow
        kind: "primary"
        glyph: Icons.plus
        text: I18n.tr("New occasion list", I18n.rev)
        onClicked: head.newList()
    }
    ToolButton {
        objectName: "tagsNewListSmall"
        visible: !head.fresh && head.narrow
        tone: "solid"
        round: true
        size: Metrics.button32
        glyph: Icons.plus
        tip: I18n.tr("New occasion list", I18n.rev)
        onClicked: head.newList()
    }
    ToolButton {
        id: more
        objectName: "tagsMore"
        tip: I18n.tr("More", I18n.rev)
        glyph: Icons.dots
        onClicked: menu.open()
        Menu {
            id: menu
            y: more.height
            entries: [
                { text: I18n.tr("Color by group", I18n.rev), checked: head.tint, keepOpen: true, enabled: !head.fresh },
                { separator: true },
                { text: I18n.tr("Export tags…", I18n.rev), enabled: !head.fresh },
                { text: I18n.tr("Import tags…", I18n.rev) }
            ]
            onChosen: index => {
                if (index === 0) {
                    head.tint = !head.tint
                    SettingsModel.keep("ui.tags.tint", String(head.tint))
                } else if (index === 2) Tags.exportTags()
                else if (index === 3) Tags.importTags()
            }
        }
    }
}
