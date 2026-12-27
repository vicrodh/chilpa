import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// What can be done with an item of a collection, or with those chosen when it
// is one of them.
Menu {
    id: menu
    objectName: "mixtapeItemMenu"
    property double mixtapeId: 0
    property var item: ({})
    property var ids: []
    signal removeAsked(var ids)
    signal moveAsked(int step)

    // `place` says where it stands, as { first, last }, or is null when it
    // cannot be moved; `plays` is whether anything of what is chosen does.
    function show(item, ids, plays, place, left, top) {
        menu.item = item
        menu.ids = ids
        const one = ids.length === 1
        title = one ? "" : I18n.trArgs("{} selected", [ids.length], I18n.rev)
        entries = [
            { text: I18n.tr("Play now", I18n.rev), act: "play", enabled: plays, glyph: Icons.playerPlayFilled, filled: true },
            { text: I18n.tr("Add to queue", I18n.rev), act: "queue", enabled: plays, glyph: Lucide.listEnd, family: Lucide.font },
            { text: I18n.tr("Play next", I18n.rev), act: "next", enabled: plays, glyph: Lucide.listStart, family: Lucide.font },
            { text: I18n.tr("Play later", I18n.rev), act: "later", enabled: plays, glyph: Lucide.listPlus, family: Lucide.font },
            { separator: true }
        ].concat(one ? [{ text: I18n.tr("Open", I18n.rev), act: "open" }] : [], one && item.artist ? [{ text: I18n.tr("Go to artist", I18n.rev), act: "artist" }] : [], [
            { text: I18n.tr("Add to collection…", I18n.rev), act: "collect", glyph: Icons.stack2 }
        ], one ? [
            { text: I18n.tr("Move up", I18n.rev), act: "up", enabled: !!place && !place.first },
            { text: I18n.tr("Move down", I18n.rev), act: "down", enabled: !!place && !place.last }
        ] : [], [
            { separator: true },
            { text: I18n.tr("Remove from collection", I18n.rev), act: "remove", glyph: Icons.trash }
        ])
        x = left
        y = top
        open()
    }
    onChosen: index => {
        const act = entries[index].act
        switch (act) {
        case "open": Mixtapes.openItem(item.id); break
        // The first of those its credit names, as from any record's menu.
        case "artist": Navigation.openCredit(item.artist, 0); break
        case "collect": Mixtapes.ask("items", JSON.stringify(ids)); break
        case "up": moveAsked(-1); break
        case "down": moveAsked(1); break
        case "remove": removeAsked(ids); break
        default: Mixtapes.use(mixtapeId, JSON.stringify(ids), act)
        }
    }
}
