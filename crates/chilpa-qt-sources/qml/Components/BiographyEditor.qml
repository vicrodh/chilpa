import QtQuick
import QtQuick.Controls.Basic as Controls
import app.chilpa.kit
import app.chilpa.sources
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// An artist's biography as the listener wants it: written by hand, deleted,
// or read from Wikipedia. Nothing is kept until Save.
Modal {
    id: editor
    objectName: "biographyEditor"
    property string artist: ""
    // Whether the page shows one the listener keeps already.
    property bool own: false
    property string source: ""
    property string url: ""
    property string first: ""
    property bool failed: false
    function edit(artist, text, own, source, url) {
        ArtistTexts.cancel()
        editor.artist = artist; editor.own = own
        editor.source = source; editor.url = url
        field.text = text; first = field.text; failed = false
        open()
        field.forceActiveFocus()
    }
    // Unchanged, the automatic one stays automatic.
    function save() {
        if (field.text === first || ArtistTexts.keep(artist, field.text, source, url)) close()
        else failed = true
    }
    preferredWidth: Metrics.settingsMaxWidth
    preferredHeight: content.implicitHeight + Metrics.modalInsets
    onClosed: ArtistTexts.cancel()
    Connections {
        target: ArtistTexts
        enabled: editor.opened
        function onSearchChanged() {
            if (ArtistTexts.search !== "found") return
            field.text = ArtistTexts.found
            editor.source = "Wikipedia"; editor.url = ArtistTexts.address
        }
    }
    Column {
        id: content
        width: parent.width; spacing: Metrics.gap12
        Text { width: parent.width; text: editor.artist; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.titleSmall; color: Theme.color.textPrimary }
        Controls.ScrollView {
            width: parent.width
            height: Metrics.artistPortrait * 3 / 2 // derived: a dozen lines
            Controls.TextArea {
                id: field
                objectName: "biographyText"
                textFormat: TextEdit.PlainText
                wrapMode: TextEdit.Wrap
                selectByMouse: true
                activeFocusOnTab: true
                placeholderText: I18n.tr("Saved empty, the page shows no biography.", I18n.rev)
                placeholderTextColor: Theme.color.textTertiary
                color: Theme.color.textPrimary
                selectionColor: Theme.color.rowSelected
                font.pointSize: Type.body
                background: Rectangle { color: Theme.color.fillField; radius: Metrics.radiusControl }
            }
        }
        Text {
            objectName: "biographySearch"
            width: parent.width; visible: text !== ""; wrapMode: Text.Wrap; textFormat: Text.PlainText
            font.pointSize: Type.meta; color: Theme.color.textSecondary
            text: editor.failed ? I18n.tr("The biography could not be saved.", I18n.rev)
                : ArtistTexts.search === "looking" ? I18n.tr("Searching Wikipedia…", I18n.rev)
                : ArtistTexts.search === "found" ? I18n.tr("Read from Wikipedia. Save keeps it.", I18n.rev)
                : ArtistTexts.search === "missing" ? I18n.tr("Wikipedia has no article for this artist.", I18n.rev)
                : ArtistTexts.search === "silent" ? I18n.tr("No answer. Try again later.", I18n.rev)
                : ArtistTexts.search === "off" ? I18n.tr("MusicBrainz is off in Settings", I18n.rev) : ""
        }
        Flow {
            width: parent.width; spacing: Metrics.gap8
            PillButton { objectName: "biographyLook"; glyph: Icons.search; text: I18n.tr("Search Wikipedia", I18n.rev); enabled: ArtistTexts.search !== "looking"; onClicked: ArtistTexts.look(editor.artist) }
            PillButton { objectName: "biographyDelete"; glyph: Icons.trash; text: I18n.tr("Delete", I18n.rev); enabled: field.text !== ""; onClicked: { ArtistTexts.cancel(); field.text = ""; editor.source = ""; editor.url = "" } }
            PillButton { objectName: "biographyAutomatic"; visible: editor.own; text: I18n.tr("Use the automatic one", I18n.rev); onClicked: { if (ArtistTexts.forget(editor.artist)) editor.close(); else editor.failed = true } }
        }
        Row {
            anchors.right: parent.right; spacing: Metrics.gap8
            PillButton { text: I18n.tr("Cancel", I18n.rev); onClicked: editor.close() }
            PillButton { objectName: "biographySave"; kind: "primary"; text: I18n.tr("Save", I18n.rev); onClicked: editor.save() }
        }
    }
}
