import QtQuick
import app.chilpa.kit
import app.chilpa.smart.lists
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"
import "../Theme"

// A smart playlist's name, rules, order and limit. While it is open, what
// the rules choose is counted once the typing rests; closing it drops the
// count under way.
Modal {
    id: editor
    objectName: "smartEditor"
    preferredWidth: SmartTheme.editorWide

    property int listId: 0
    property string description: ""
    property var rules: blank()
    property string error: ""
    property var counted: null
    // What a rule can be made of, read when the editor opens.
    property var parts: ({ fields: [], sorts: [], templates: [], depth: 2, limits: {} })
    signal saved(int id)

    function blank() { return { version: 1, root: { match_mode: "all", rules: [] }, sort: { field: "artist", direction: "asc" } } }
    // Rules stored without an order or a scope are read with the usual ones.
    function whole(rules) { return Object.assign(blank(), rules || {}) }
    function show(id, given) {
        parts = JSON.parse(SmartLists.editor())
        const kept = id > 0 ? JSON.parse(SmartLists.stored(id)) : ({})
        listId = id
        title.text = kept.name || ""
        description = kept.description || ""
        // Rules a newer Chilpa wrote are not opened: saving would lose them.
        error = id > 0 && !kept.definition ? kept.error || I18n.tr("that list is gone", I18n.rev) : ""
        readable = error === ""
        rules = whole(given ? JSON.parse(given) : kept.definition)
        counted = null
        open()
        if (readable) { count(); if (id === 0) title.focusInput() }
    }
    property bool readable: true
    function change(next) { rules = Object.assign({}, rules, next); error = ""; rest.restart() }
    function count() { SmartLists.preview(JSON.stringify(rules)) }
    function save() {
        // A name still being typed in a rule is one of its names.
        settled.forceActiveFocus()
        const done = JSON.parse(SmartLists.save(listId, title.text, description, JSON.stringify(rules)))
        if (done.error) { error = done.error; return }
        close()
        saved(done.id)
    }
    onClosed: { rest.stop(); SmartLists.dropPreview() }

    Timer { id: rest; interval: SmartTheme.previewRest; onTriggered: editor.count() }
    Connections {
        target: SmartLists
        enabled: editor.opened
        function onPreviewed(result) { editor.counted = JSON.parse(result) }
    }

    Item { id: settled }
    Column {
        width: parent.width
        spacing: Metrics.gap14

        Text {
            text: editor.listId > 0 ? I18n.tr("Edit smart playlist", I18n.rev) : I18n.tr("New smart playlist", I18n.rev)
            font.pointSize: Type.titleSmall
            font.weight: Type.bold
            color: Theme.color.textPrimary
        }
        Item {
            width: parent.width
            height: Metrics.fieldHeightLarge
            TextField {
                id: title
                objectName: "smartName"
                anchors.left: parent.left
                anchors.right: templates.visible ? templates.left : parent.right
                anchors.rightMargin: templates.visible ? Metrics.gap8 : 0
                height: parent.height
                enabled: editor.readable
                placeholder: I18n.tr("Name", I18n.rev)
                onTextEdited: editor.error = ""
            }
            SelectField {
                id: templates
                objectName: "smartTemplates"
                visible: editor.listId === 0
                anchors.right: parent.right
                width: Math.min(wholeWidth, parent.width / 2) // derived: half the line at the most
                placeholder: I18n.tr("Start from a template", I18n.rev)
                options: editor.parts.templates.map(one => one.name)
                values: editor.parts.templates.map(one => one.key)
                onPicked: key => {
                    const from = editor.parts.templates.find(one => one.key === key)
                    if (title.text.trim() === "") title.text = from.name
                    editor.rules = editor.whole(from.definition)
                    editor.error = ""
                    editor.count()
                }
            }
        }
        SmartRuleGroup {
            objectName: "smartRoot"
            visible: editor.readable
            width: parent.width
            group: editor.rules.root
            fields: editor.parts.fields
            deepest: editor.parts.depth
            onEdited: group => editor.change({ root: group })
        }
        SmartLimitBar {
            objectName: "smartBounds"
            visible: editor.readable
            width: parent.width
            sort: editor.rules.sort
            limit: editor.rules.limit || null
            sorts: editor.parts.sorts
            most: editor.parts.limits
            onEdited: (sort, limit) => editor.change({ sort: sort, limit: limit })
        }
        Text {
            objectName: "smartCount"
            width: parent.width
            visible: text !== ""
            wrapMode: Text.WordWrap
            text: editor.error || (!editor.counted ? "" : editor.counted.error || editor.counted.empty
                || I18n.trCount("{} track matches", "{} tracks match", editor.counted.matched, I18n.rev))
            font.pointSize: Type.body
            color: editor.error || (editor.counted && editor.counted.error) ? Theme.color.statusNegative : Theme.color.textSecondary
        }
        Row {
            anchors.right: parent.right
            spacing: Metrics.gap8
            PillButton { kind: "ghost"; text: I18n.tr("Cancel", I18n.rev); onClicked: editor.close() }
            PillButton {
                objectName: "smartSave"
                kind: "primary"
                visible: editor.readable
                enabled: title.text.trim() !== ""
                text: I18n.tr("Save", I18n.rev)
                onClicked: editor.save()
            }
        }
    }
}
