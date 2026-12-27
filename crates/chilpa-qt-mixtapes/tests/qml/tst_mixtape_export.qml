import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.mixtapes
import "../../qml/Components"
import "../../qml/Patterns"

// A collection written to a file: what its menu asks for, and what is said
// while its items are read and once it is written.
TestCase {
    id: test
    name: "MixtapeExport"
    when: windowShown
    visible: true
    width: 1100
    height: 800

    Component { id: hostOf; MixtapesHost {} }
    Component { id: menuOf; MixtapeMenu {} }
    function init() { Mixtapes.reset(); Prefs.collectionsOn = true }
    function cleanup() { Mixtapes.reset(); Prefs.collectionsOn = false; I18n.choose("en") }

    function ended(result) { Mixtapes.exporting = false; Mixtapes.exported(JSON.stringify(result)) }
    function begun(host) {
        Mixtapes.exporting = true
        const notice = findChild(host, "mixtapeExportLoader").item
        tryCompare(notice, "opened", true)
        return notice
    }
    function said(notice, name) { const text = findChild(notice.contentItem, "mixtapeExport" + name); return text.visible ? text.text : "" }

    function test_the_menu_asks_for_a_file_with_or_without_paths() {
        const menu = createTemporaryObject(menuOf, test)
        menu.show(Mixtapes.mixtape(4, "Road"), 0, 0)
        const at = act => menu.entries.findIndex(entry => entry.act === act)
        compare([menu.entries[at("export")].text, menu.entries[at("exportPlain")].text], ["Export…", "Export plain data…"])
        menu.chosen(at("export"))
        menu.chosen(at("exportPlain"))
        compare(Mixtapes.noted, ["export:4:false", "export:4:true"])
        menu.show(Mixtapes.mixtape(5, "Nothing in it", { count: 0 }), 0, 0)
        verify(!menu.entries[at("export")].enabled && !menu.entries[at("exportPlain")].enabled)
        menu.close()
    }

    function test_an_export_says_what_it_left_out() {
        const host = createTemporaryObject(hostOf, test)
        verify(!findChild(host, "mixtapeExportLoader").active, "nothing is built before it is asked for")
        const notice = begun(host)
        compare([said(notice, "Title"), said(notice, "Message"), said(notice, "LeftOut"), said(notice, "Missed")], ["Exporting the collection", "Reading what is in it…", "", ""])
        ended({ written: 12, left_out: 1, missed: "2 of 9 items could not be opened: A, B", error: "" })
        verify(notice.opened)
        compare([said(notice, "Title"), said(notice, "Message")], ["Collection exported", "12 tracks were written."])
        compare(said(notice, "LeftOut"), "1 track is not a file on this computer and was left out; an XSPF or JSON file keeps it by name.")
        compare(said(notice, "Missed"), "2 of 9 items could not be opened: A, B")
        findChild(notice.contentItem, "mixtapeExportClose").clicked()
        tryCompare(notice, "opened", false)
        compare(Mixtapes.noted, [], "it was over")
        // The next one starts again from nothing.
        begun(host)
        compare([said(notice, "Title"), said(notice, "Missed")], ["Exporting the collection", ""])
        ended({ written: 1, left_out: 0, missed: "", error: "" })
        compare([said(notice, "Message"), said(notice, "LeftOut"), said(notice, "Missed")], ["1 track was written.", "", ""])
        notice.close()
    }

    function test_a_failure_says_why_and_which() {
        const notice = begun(createTemporaryObject(hostOf, test))
        ended({ written: 0, left_out: 0, missed: "1 of 1 items could not be opened: A", error: "Nothing in this collection can be played now." })
        compare([said(notice, "Title"), said(notice, "Message"), said(notice, "Missed")],
            ["The collection could not be exported", "Nothing in this collection can be played now.", "1 of 1 items could not be opened: A"])
        notice.close()
    }

    function test_closed_while_it_reads_it_is_given_up_data() {
        return [{ tag: "with its button", close: notice => mouseClick(findChild(notice.contentItem, "mixtapeExportClose")) }, { tag: "with Escape", close: () => keyClick(Qt.Key_Escape) },
            { tag: "with Enter", close: () => keyClick(Qt.Key_Return) }]
    }
    function test_closed_while_it_reads_it_is_given_up(data) {
        const notice = begun(createTemporaryObject(hostOf, test))
        compare(findChild(notice.contentItem, "mixtapeExportClose").text, "Cancel")
        data.close(notice)
        tryCompare(notice, "opened", false)
        compare(Mixtapes.noted, ["cancelExport"])
        wait(20)
        verify(!notice.opened)
    }
}
