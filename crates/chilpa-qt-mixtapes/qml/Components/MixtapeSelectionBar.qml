import QtQuick
import app.chilpa.kit
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// What can be done with the items chosen, in the order of their menu.
MixtapeBar {
    id: bar
    property double mixtapeId: 0
    property var ids: []
    // Whether any of them can be played.
    property bool plays: true
    signal removeAsked()
    signal finished()
    readonly property string chosen: JSON.stringify(ids)
    text: I18n.trArgs("{} selected", [ids.length], I18n.rev)

    IconButton { objectName: "mixtapeChosenQueue"; enabled: bar.plays; glyph: Lucide.listEnd; iconFamily: Lucide.font; tip: I18n.tr("Add to queue", I18n.rev); onClicked: Mixtapes.use(bar.mixtapeId, bar.chosen, "queue") }
    IconButton { objectName: "mixtapeChosenNext"; enabled: bar.plays; glyph: Lucide.listStart; iconFamily: Lucide.font; tip: I18n.tr("Play next", I18n.rev); onClicked: Mixtapes.use(bar.mixtapeId, bar.chosen, "next") }
    IconButton { objectName: "mixtapeChosenLater"; enabled: bar.plays; glyph: Lucide.listPlus; iconFamily: Lucide.font; tip: I18n.tr("Play later", I18n.rev); onClicked: Mixtapes.use(bar.mixtapeId, bar.chosen, "later") }
    IconButton { objectName: "mixtapeChosenCollect"; glyph: Icons.stack2; tip: I18n.tr("Add to collection…", I18n.rev); onClicked: Mixtapes.ask("items", bar.chosen) }
    IconButton { objectName: "mixtapeChosenRemove"; glyph: Icons.trash; tip: I18n.tr("Remove from collection", I18n.rev); onClicked: bar.removeAsked() }
    Rectangle { anchors.verticalCenter: parent.verticalCenter; width: 1; height: Metrics.iconNav; color: Theme.color.strokeHairline }
    IconButton { objectName: "mixtapeChosenDone"; glyph: Icons.x; tip: I18n.tr("Finish selecting", I18n.rev); onClicked: bar.finished() }
}
