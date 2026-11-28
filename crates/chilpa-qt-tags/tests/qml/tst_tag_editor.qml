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

    function init() {
        Tags.asked.length = 0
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

    function test_a_record_line_opens_the_editor_for_the_record() {
        const line = createTemporaryObject(lineOf, this, { albumId: 5 })
        let asked = []
        const watch = function(kind, ids, focus) { asked = [kind, ids, focus] }
        Tags.editRequested.connect(watch)
        mouseClick(findChild(line, "albumTag"))
        Tags.editRequested.disconnect(watch)
        compare(asked, ["album", "[5]", true])
    }
}
