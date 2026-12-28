import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.smart.lists
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// What can be done with a smart playlist from a list of them: the sidebar's
// and the playlist manager's.
Menu {
    id: menu
    objectName: "smartListMenu"
    property var list: ({})

    function show(list, left, top) {
        menu.list = list
        entries = [
            { text: I18n.tr("Open playlist", I18n.rev), act: "open" },
            { text: I18n.tr("Play now", I18n.rev), act: "play" },
            { text: I18n.tr("Shuffle", I18n.rev), act: "shuffle" },
            { text: I18n.tr("Add to queue", I18n.rev), act: "queue" },
            { separator: true },
            { text: I18n.tr("Edit rules…", I18n.rev), act: "edit" },
            { text: I18n.tr("Save as static playlist…", I18n.rev), act: "freeze" },
            { text: list.visible ? I18n.tr("Hide from sidebar", I18n.rev) : I18n.tr("Show in sidebar", I18n.rev), act: "visible" },
            { text: I18n.tr("Move up", I18n.rev), act: "up" },
            { text: I18n.tr("Move down", I18n.rev), act: "down" },
            { separator: true },
            { text: I18n.tr("Delete…", I18n.rev), act: "delete" }]
        if (Prefs.collectionsOn) entries = entries.slice(0, 4).concat([{ text: I18n.tr("Add to collection…", I18n.rev), act: "collect", glyph: Icons.stack2 }], entries.slice(4))
        x = left
        y = top
        open()
    }
    onChosen: index => {
        const act = entries[index].act, id = list.id
        switch (act) {
        case "open": Navigation.go("smartPlaylist", id); break
        case "edit": SmartLists.editAsked(id, ""); break
        case "freeze": SmartLists.freezeAsked(id, list.name); break
        case "visible": SmartLists.setVisible(id, !list.visible); break
        case "collect": Mixtapes.ask("smart", JSON.stringify([id])); break
        case "up": SmartLists.moveBy(id, -1); break
        case "down": SmartLists.moveBy(id, 1); break
        case "delete": SmartLists.deleteAsked(id, list.name); break
        default: SmartLists.useList(id, act)
        }
    }
}
