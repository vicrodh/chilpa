import QtQuick
import app.chilpa.kit
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// A collection on its way to a file, and then what writing it left: how many
// tracks went in, how many had no file here, and which items did not open.
// Closed before that, nothing is written.
Modal {
    id: outcome
    objectName: "mixtapeExport"
    // `{written, left_out, missed, error}`, or null while its items are read.
    property var result: null
    readonly property string error: result?.error || ""

    function begin() { result = null; open(); button.forceActiveFocus() }
    onClosed: if (Mixtapes.exporting) Mixtapes.cancelExport()

    component Said: Text {
        width: parent.width
        visible: text !== ""
        textFormat: Text.PlainText
        wrapMode: Text.WrapAtWordBoundaryOrAnywhere
        font.pointSize: Type.body
        color: Theme.color.textSecondary
    }

    Column {
        width: parent.width
        spacing: Metrics.gap12
        Said {
            objectName: "mixtapeExportTitle"
            text: outcome.result === null ? I18n.tr("Exporting the collection", I18n.rev)
                : outcome.error !== "" ? I18n.tr("The collection could not be exported", I18n.rev) : I18n.tr("Collection exported", I18n.rev)
            font.pointSize: Type.titleSmall
            font.weight: Type.bold
            color: Theme.color.textPrimary
        }
        Said {
            objectName: "mixtapeExportMessage"
            text: outcome.result === null ? I18n.tr("Reading what is in it…", I18n.rev) : outcome.error !== "" ? outcome.error
                : I18n.trCount("{} track was written.", "{} tracks were written.", outcome.result.written || 0, I18n.rev)
        }
        Said {
            objectName: "mixtapeExportLeftOut"
            text: (outcome.result?.left_out || 0) === 0 ? ""
                : I18n.trCount("{} track is not a file on this computer and was left out; an XSPF or JSON file keeps it by name.",
                    "{} tracks are not files on this computer and were left out; an XSPF or JSON file keeps them by name.", outcome.result.left_out, I18n.rev)
        }
        Said { objectName: "mixtapeExportMissed"; text: outcome.result?.missed || "" }
        PillButton {
            id: button
            objectName: "mixtapeExportClose"
            anchors.right: parent.right
            kind: outcome.result === null ? "secondary" : "primary"
            text: outcome.result === null ? I18n.tr("Cancel", I18n.rev) : I18n.tr("Close", I18n.rev)
            onClicked: outcome.close()
        }
    }
}
