import QtQuick
import app.chilpa.kit
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// What was just taken out, and the way back. It stays until something else is
// done or the page is left, which is when `Mixtapes.undo` empties.
MixtapeBar {
    id: bar
    readonly property var removed: Mixtapes.undo === "" ? [] : JSON.parse(Mixtapes.undo).removed
    visible: removed.length > 0
    text: removed.length === 1 ? I18n.trArgs("Removed “{}”", [removed[0].item.title.replace(/\s+/g, " ")], I18n.rev)
        : I18n.trCount("{} item removed", "{} items removed", removed.length, I18n.rev)
    PillButton { objectName: "mixtapeUndo"; kind: "ghost"; glyph: Icons.arrowBackUp; text: I18n.tr("Undo", I18n.rev); onClicked: Mixtapes.change(Mixtapes.undo) }
}
