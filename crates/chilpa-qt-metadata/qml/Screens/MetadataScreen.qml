import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.metadata
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns"
import "../Components"
import "../Patterns"

// The metadata editor on one record (the route's id), laid out as QBZ's:
// the tracks as a spreadsheet and the record's column beside them, under a
// header that stays. The form lives in the facade; this screen shows what
// `MetadataEditor.document` says and hands every change back. Writing into
// the files is asked first; closing with changes, too. A save that lands
// takes the person to the record.
Item {
    id: page

    readonly property var doc: JSON.parse(MetadataEditor.document(MetadataEditor.rev))
    readonly property real contentWidth: width - Metrics.contentX * 2 // derived: padding on both sides
    property bool saving: false
    property double albumId: 0
    // Several records to join as the discs of one, as a JSON list of ids.
    property string routeKey: ""
    readonly property var joined: { try { return JSON.parse(routeKey || "[]") } catch (_) { return [] } }
    readonly property bool joins: joined.length > 1
    readonly property double firstId: joins ? joined[0] : albumId

    function ensure() {
        if (firstId <= 0)
            return
        if (doc.state !== "closed" && doc.album_id === firstId && JSON.stringify(doc.joined || []) === JSON.stringify(joins ? joined : []))
            return
        // One record is open at a time: another with changes asks first.
        if (doc.state === "ready" && doc.dirty)
            switchRecord.open()
        else
            openRecord()
    }
    function openRecord() {
        if (joins)
            MetadataEditor.openAlbums(JSON.stringify(joined))
        else
            MetadataEditor.openAlbum(albumId, 0)
    }
    Component.onCompleted: ensure()

    onDocChanged: {
        if (doc.state === "saving")
            saving = true
        else if (saving) {
            saving = false
            // Saved: the record, as the library now has it.
            if (doc.state === "closed" && doc.error === "")
                Navigation.go("album", doc.album_id)
        }
    }

    function askSave() {
        page.forceActiveFocus()
        if (doc.save && doc.save.mode === "files")
            writeFiles.open()
        else if (doc.save && doc.save.mode === "xml")
            writeXml.open()
        else
            MetadataEditor.save()
    }
    DiscogsQuotaHost { current: page.visible }
    function askClose() {
        page.forceActiveFocus()
        if (doc.dirty)
            discard.open()
        else
            leave()
    }
    function leave() {
        MetadataEditor.close()
        if (Navigation.canBack)
            Navigation.back()
        else
            Navigation.go("album", page.doc.album_id > 0 ? page.doc.album_id : page.firstId)
    }

    MetadataHeader {
        id: header
        x: Metrics.contentX
        y: Metrics.contentTop
        width: page.contentWidth
        doc: page.doc
        onSaveAsked: page.askSave()
        onCloseAsked: page.askClose()
        onDropSidecarAsked: { page.forceActiveFocus(); dropSidecar.open() }
        onReplaceAsked: { page.forceActiveFocus(); replace.open() }
    }

    Row {
        id: reopen
        x: Metrics.contentX
        anchors.top: header.bottom
        anchors.topMargin: Metrics.gap12
        visible: page.doc.state === "closed" || page.doc.state === "opening"
        height: visible ? Metrics.pillHeight : 0
        spacing: Metrics.gap8
        Text {
            anchors.verticalCenter: parent.verticalCenter
            text: page.doc.state === "opening" ? I18n.tr("Reading the files…", I18n.rev) : I18n.tr("The record is not open in the editor.", I18n.rev)
            font.pointSize: Type.body
            color: Theme.color.textSecondary
        }
        PillButton {
            visible: page.doc.state === "closed"
            text: I18n.tr("Open it again", I18n.rev)
            onClicked: page.joins ? page.openRecord() : MetadataEditor.openAlbum(page.doc.album_id > 0 ? page.doc.album_id : page.albumId, 0)
        }
    }

    // Two panes side by side, each scrolling on its own; the page does not.
    // They end where the player bar begins.
    Item {
        id: body
        x: Metrics.contentX
        anchors.top: reopen.bottom
        anchors.topMargin: Metrics.gap12
        anchors.bottom: parent.bottom
        anchors.bottomMargin: Metrics.playerSpace + Metrics.playerBottom * 2 // derived: clear of the player bar, as tall as it stands
        Behavior on anchors.bottomMargin { NumberAnimation { duration: Motion.panel; easing.type: Easing.OutCubic } }
        width: page.contentWidth
        visible: page.doc.state === "ready" || page.doc.state === "checking" || page.doc.state === "saving"
        enabled: page.doc.state === "ready"

        MetadataTracks {
            id: tracks
            width: Math.min(Math.floor((body.width - Metrics.gap12) * 8 / 12), body.width - Metrics.gap12 - Metrics.metadataColumnMin) // derived: QBZ's 8 of 12, leaving the record's column its least
            height: body.height
            doc: page.doc
        }
        MetadataAlbum {
            x: tracks.width + Metrics.gap12
            width: body.width - x
            height: body.height
            doc: page.doc
        }
    }

    ConfirmDialog {
        id: writeFiles
        title: I18n.tr("Write into the audio files?", I18n.rev)
        message: I18n.tr("Each file is copied, the copy is written and read back, and only then does it replace the original. It needs as much free space as the record takes. What is written cannot be undone.", I18n.rev)
        confirmText: I18n.tr("Write into the files", I18n.rev)
        destructive: true
        doubleConfirmation: true
        onConfirmed: MetadataEditor.save()
    }
    ConfirmDialog {
        id: writeXml
        title: I18n.tr("Write the external SACD XML?", I18n.rev)
        message: I18n.tr("The ISO stays untouched. Supported metadata goes into the XML; other fields and cover art use a Chilpa sidecar.", I18n.rev)
        confirmText: I18n.tr("Write XML", I18n.rev)
        destructive: true
        doubleConfirmation: true
        onConfirmed: MetadataEditor.save()
    }
    MetadataReplace {
        id: replace
        fields: page.doc.replaceable || []
        onReplaceAsked: (field, find, replacement, whole, matchCase) => MetadataEditor.substitute(field, find, replacement, whole, matchCase)
    }
    ConfirmDialog {
        id: dropSidecar
        title: I18n.tr("Delete the sidecar?", I18n.rev)
        message: I18n.tr("What the sidecar says of this record goes, and its tracks show what their files say again. Changes not saved are lost too. This cannot be undone.", I18n.rev)
        confirmText: I18n.tr("Delete sidecar", I18n.rev)
        destructive: true
        onConfirmed: MetadataEditor.dropSidecar()
    }
    ConfirmDialog {
        id: switchRecord
        title: I18n.tr("Discard the changes to the other record?", I18n.rev)
        message: I18n.trArgs("“{}” has changes that were not saved. Opening this record loses them.", [(page.doc.album || []).length > 0 ? page.doc.album[0].value : ""], I18n.rev)
        confirmText: I18n.tr("Discard", I18n.rev)
        destructive: true
        onConfirmed: page.openRecord()
        onDismissed: {
            if ((page.doc.joined || []).length > 1)
                Navigation.goKey("metadata", JSON.stringify(page.doc.joined))
            else
                Navigation.go("metadata", page.doc.album_id)
        }
    }
    ConfirmDialog {
        id: discard
        title: I18n.tr("Discard the changes?", I18n.rev)
        message: I18n.tr("Nothing has been saved. Closing the editor loses what was changed.", I18n.rev)
        confirmText: I18n.tr("Discard", I18n.rev)
        destructive: true
        onConfirmed: page.leave()
    }
}
