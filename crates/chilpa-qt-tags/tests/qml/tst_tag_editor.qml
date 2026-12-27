import QtQuick
import QtTest
import app.chilpa
import app.chilpa.tags
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Screens"
import "../../qml/Components"

// The editor the menus open, and a record's tag line.
TestCase {
    name: "TagEditor"
    when: windowShown
    visible: true
    width: 900
    height: 700

    Component { id: hostOf; TagEditorHost { anchors.fill: parent } }
    Component { id: lineOf; TagLine { width: 600 } }

    property var held: null
    function init() {
        Tags.asked.length = 0
        if (!held) held = Tags.editorDoc
        Tags.editorDoc = held
    }

    function test_a_menu_opens_the_editor_with_what_the_selection_has() {
        const host = createTemporaryObject(hostOf, this)
        Tags.edit("tracks", "[7,8]", true)
        const editor = findChild(host, "tagEditor")
        tryVerify(() => editor.opened)
        compare(editor.total, 2)
        compare(editor.held.length, 1)
    }

    function test_enter_makes_a_tag_that_does_not_exist() {
        const host = createTemporaryObject(hostOf, this)
        Tags.edit("tracks", "[7]", true)
        const editor = findChild(host, "tagEditor")
        tryVerify(() => editor.opened)
        const field = findChild(editor, "tagEditorField")
        field.text = "Rain"
        editor.typed = "Rain"
        field.accepted()
        verify(Tags.asked.indexOf("apply:tracks:[7]:Rain:0:true") >= 0, Tags.asked.join(" | "))
    }

    // Chilpa's words are there whether Moods is on or not.
    function test_the_five_words_are_offered_and_put_on_with_the_keys() {
        Tags.moods = false
        const host = createTemporaryObject(hostOf, this)
        Tags.edit("tracks", "[7,8]", false)
        const editor = findChild(host, "tagEditor")
        tryVerify(() => editor.opened)
        const words = findChild(editor, "tagEditorWords")
        const chips = words.children.filter(chip => chip.suggestion === true)
        compare(chips.map(chip => chip.label), ["Relaxed", "Happy", "Melancholic", "Party", "Intense"])
        const button = findChild(chips[2], "tagChipButton")
        compare(button.Accessible.name, "Add Melancholic")
        button.forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_Space)
        verify(Tags.asked.indexOf("word:mood.sad") >= 0, Tags.asked.join(" | "))
    }

    function test_a_match_is_picked_with_the_keys() {
        Tags.editorDoc = Object.assign({}, held, { tags: [], all: [{ id: 1, label: "Rain", group: "mine", uses: 3 }, { id: 2, label: "Rainbow", group: "mine", uses: 2 }] })
        const host = createTemporaryObject(hostOf, this)
        Tags.edit("tracks", "[7]", true)
        const editor = findChild(host, "tagEditor")
        tryVerify(() => editor.opened)
        editor.typed = "rain"
        const second = findChild(editor, "tagEditorCreate").parent.children.find(row => row.objectName === "tagEditorMatch2")
        for (let at = 0; at < 6 && !second.activeFocus; at++) keyClick(Qt.Key_Tab)
        keyClick(Qt.Key_Return)
        verify(Tags.asked.indexOf("apply:tracks:[7]::2:true") >= 0, Tags.asked.join(" | "))
    }

    // The dashed Tag chip at the end of a record's chips opens the editor for
    // the record, from the pointer or the keyboard.
    function test_a_record_line_opens_the_editor_for_the_record() {
        const line = createTemporaryObject(lineOf, this, { albumId: 5 })
        const chip = findChild(line, "albumTagChip")
        compare(chip.height, Metrics.chipCompact)
        let asked = []
        const watch = function(kind, ids, focus) { asked = [kind, ids, focus] }
        Tags.editRequested.connect(watch)
        mouseClick(chip)
        compare(asked, ["album", "[5]", true])
        asked = []
        chip.forceActiveFocus()
        keyClick(Qt.Key_Space)
        Tags.editRequested.disconnect(watch)
        compare(asked, ["album", "[5]", true])
    }
    // A record's tags and the Tag chip share one line of 22 high chips, and
    // the line knows what they take; with no tags it is the Tag chip alone.
    function test_a_record_line_is_one_line_of_small_chips() {
        const line = createTemporaryObject(lineOf, this, { albumId: 5 })
        const chip = findChild(line, "albumTagChip")
        tryVerify(() => line.naturalWidth > chip.implicitWidth)
        compare(line.height, Metrics.chipCompact)
        const kept = Tags.editorDoc
        Tags.editorDoc = Object.assign({}, kept, { tags: [] })
        Tags.rev++
        tryCompare(line, "naturalWidth", chip.implicitWidth)
        Tags.editorDoc = kept
        Tags.rev++
    }
}
