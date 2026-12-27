import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// What can be done with a collection from a list of them.
Menu {
    id: menu
    objectName: "mixtapeMenu"
    property var mixtape: ({})
    // Where that page is open already, there is nothing to open.
    property bool onItsPage: false
    property var place: ({})
    // What it was asked from can be over the page.
    signal pageOpened()

    // `place` says where it stands in the listener's own order, as { first,
    // last }; without it the menu does not move it. Where some are out of
    // sight, `up` and `down` say how far the next one in sight is.
    function show(mixtape, left, top, place) {
        menu.mixtape = mixtape
        menu.place = place || ({})
        const holds = mixtape.count > 0
        entries = (onItsPage ? [] : [{ text: I18n.tr("Open", I18n.rev), act: "open" }]).concat([
            { text: I18n.tr("Play now", I18n.rev), act: "play", enabled: holds },
            { text: I18n.tr("Shuffle", I18n.rev), act: "shuffle", enabled: holds },
            { text: I18n.tr("Add to queue", I18n.rev), act: "queue", enabled: holds },
            { text: I18n.tr("Play next", I18n.rev), act: "next", enabled: holds },
            { text: I18n.tr("Play later", I18n.rev), act: "later", enabled: holds },
            { separator: true },
            { text: I18n.tr("Rename", I18n.rev), act: "edit" }
        ]).concat(Prefs.collectionsInSidebar ? [
            { text: mixtape.visible ? I18n.tr("Hide from sidebar", I18n.rev) : I18n.tr("Show in sidebar", I18n.rev), act: "visible" }
        ] : []).concat(place ? [
            { text: I18n.tr("Move up", I18n.rev), act: "up", enabled: !place.first },
            { text: I18n.tr("Move down", I18n.rev), act: "down", enabled: !place.last }
        ] : []).concat([
            { separator: true },
            { text: I18n.tr("Export…", I18n.rev), act: "export", enabled: holds },
            { text: I18n.tr("Export plain data…", I18n.rev), act: "exportPlain", enabled: holds },
            { separator: true },
            { text: I18n.tr("Delete…", I18n.rev), act: "delete" }
        ])
        x = left
        y = top
        open()
    }
    function change(command) { Mixtapes.change(JSON.stringify(Object.assign({ id: mixtape.id }, command))) }
    onChosen: index => {
        const act = entries[index].act
        switch (act) {
        case "open": Navigation.go("collection", mixtape.id); pageOpened(); break
        case "edit": Mixtapes.editAsked(mixtape.id); break
        case "visible": change({ do: "visible", visible: !mixtape.visible }); break
        case "up": change({ do: "move", step: place.up || -1 }); break
        case "down": change({ do: "move", step: place.down || 1 }); break
        case "export": Mixtapes.exportTo(mixtape.id, false); break
        case "exportPlain": Mixtapes.exportTo(mixtape.id, true); break
        case "delete": Mixtapes.deleteAsked(mixtape.id, mixtape.name); break
        default: Mixtapes.use(mixtape.id, "[]", act)
        }
    }
}
