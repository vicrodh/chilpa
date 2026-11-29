import QtQuick
import app.chilpa.kit
import app.chilpa
import app.chilpa.tags
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"
import "../Components"

// The tags of what a menu chose: tracks, a record or items a source lists.
// Typing finds a tag or makes one; Enter takes the first match, or makes
// the tag when none is exact. What the analyzer would suggest shows only
// when it is ready.
Modal {
    id: editor
    objectName: "tagEditor"
    preferredWidth: Math.min(TagsTheme.editorWide, parent ? parent.width - Metrics.modalInset : TagsTheme.editorWide)

    property string kind: "tracks"
    property string ids: "[]"
    property string typed
    readonly property var doc: opened ? JSON.parse(Tags.editor(kind, ids, Tags.rev + I18n.rev) || "{}") : ({})
    readonly property int total: doc.total || 0
    readonly property var held: doc.tags || []
    readonly property string wanted: typed.trim().toLocaleLowerCase()
    readonly property var matches: wanted === "" ? [] : (doc.all || []).filter(tag => tag.label.toLocaleLowerCase().indexOf(wanted) >= 0
        && !held.some(own => own.id === tag.id && own.have === total)).slice(0, TagsTheme.matches)
    readonly property bool exact: (doc.all || []).some(tag => tag.label.toLocaleLowerCase() === wanted)

    function show(nextKind, nextIds, focus) {
        kind = nextKind
        ids = nextIds
        field.text = ""
        typed = ""
        open()
        if (focus) field.forceActiveFocus()
    }
    function add(tag, name) {
        Tags.apply(kind, ids, name || "", tag || 0, true)
        field.text = ""
        typed = ""
    }

    Column {
        width: parent.width
        spacing: Metrics.gap12

        Row {
            spacing: Metrics.gap8
            Text { text: I18n.tr("Tags", I18n.rev); color: Theme.color.textPrimary; font.pixelSize: Type.section; font.weight: Type.heading }
            Text {
                anchors.baseline: parent.children[0].baseline
                text: editor.kind.indexOf("album") === 0 ? I18n.trCount("{} record", "{} records", editor.total, I18n.rev)
                                                        : I18n.trCount("{} track", "{} tracks", editor.total, I18n.rev)
                color: Theme.color.textTertiary
                font.pixelSize: Type.meta
            }
        }

        Flow {
            objectName: "tagEditorHeld"
            width: parent.width
            spacing: Metrics.gap6
            Repeater {
                model: editor.held
                delegate: TagChip {
                    required property var modelData
                    readonly property bool recordOnly: modelData.record === modelData.have && modelData.have === editor.total
                    label: modelData.label
                    group: modelData.group
                    detail: recordOnly ? I18n.tr("from its record", I18n.rev)
                          : modelData.have < editor.total ? I18n.trArgs("{} of {}", [modelData.have, editor.total], I18n.rev) : ""
                    removable: !recordOnly
                    onRemoved: Tags.apply(editor.kind, editor.ids, "", modelData.id, false)
                }
            }
        }

        TextField {
            id: field
            objectName: "tagEditorField"
            width: parent.width
            placeholder: I18n.tr("Find or add a tag", I18n.rev)
            onTextEdited: editor.typed = text
            onAccepted: {
                if (editor.wanted === "") return
                if (editor.matches.length > 0) editor.add(editor.matches[0].id)
                else editor.add(0, editor.typed.trim())
            }
        }

        Column {
            width: parent.width
            visible: editor.wanted !== ""
            Repeater {
                model: editor.matches
                delegate: Rectangle {
                    id: match
                    required property var modelData
                    width: parent.width
                    height: Metrics.button32
                    radius: Metrics.radiusItem
                    color: hover.hovered ? Theme.color.stateHover : "transparent"
                    Row {
                        x: Metrics.gap8
                        height: parent.height
                        spacing: Metrics.gap8
                        Rectangle { anchors.verticalCenter: parent.verticalCenter; width: TagsTheme.dot; height: TagsTheme.dot; radius: TagsTheme.dot / 2; color: TagsTheme.of(match.modelData.group) } // derived: a round dot
                        Text { anchors.verticalCenter: parent.verticalCenter; text: match.modelData.label; color: Theme.color.textPrimary; font.pixelSize: Type.row }
                        Text { anchors.verticalCenter: parent.verticalCenter; text: match.modelData.uses; color: Theme.color.textTertiary; font.pixelSize: Type.small }
                    }
                    HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: editor.add(match.modelData.id) }
                }
            }
            Rectangle {
                objectName: "tagEditorCreate"
                visible: !editor.exact
                width: parent.width
                height: Metrics.button32
                radius: Metrics.radiusItem
                color: create.hovered ? Theme.color.stateHover : "transparent"
                Text {
                    x: Metrics.gap8
                    anchors.verticalCenter: parent.verticalCenter
                    text: I18n.trArgs("Create “{}”", [editor.typed.trim()], I18n.rev)
                    color: Theme.color.textPrimary
                    font.pixelSize: Type.row
                }
                HoverHandler { id: create; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: editor.add(0, editor.typed.trim()) }
            }
        }

        Column {
            width: parent.width
            spacing: Metrics.gap6
            visible: editor.doc.mood === true && (editor.doc.suggested || []).length > 0
            Text { text: I18n.tr("Suggested by Mood", I18n.rev); color: Theme.color.textTertiary; font.pixelSize: Type.small }
            Flow {
                width: parent.width
                spacing: Metrics.gap6
                Repeater {
                    model: editor.doc.suggested || []
                    delegate: TagChip {
                        required property var modelData
                        label: modelData.label
                        suggestion: true
                        onTaken: Tags.acceptWord(editor.kind, editor.ids, modelData.key)
                    }
                }
            }
        }

        PillButton {
            anchors.right: parent.right
            kind: "primary"
            text: I18n.tr("Done", I18n.rev)
            onClicked: editor.close()
        }
    }
}
