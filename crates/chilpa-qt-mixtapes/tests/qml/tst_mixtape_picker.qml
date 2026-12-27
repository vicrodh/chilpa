import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Patterns"

// The picker every menu opens: what is added, the collections there are and
// a new one; the one that has it all, which asks first; and what stays when
// something goes wrong or comes late.
TestCase {
    id: test
    name: "MixtapePicker"
    when: windowShown
    visible: true
    width: 1100
    height: 800

    Component { id: hostOf; MixtapesHost {} }
    property var host: null
    property var picker: null

    readonly property string album: '[{"kind":"album","title":"One \\"two\\" \\\\ {}"}]'

    function init() {
        Mixtapes.reset()
        host = createTemporaryObject(hostOf, test)
        picker = null
    }
    function cleanup() { if (picker) picker.close(); I18n.choose("en") }

    function lists() {
        return [Mixtapes.mixtape(1, "Road", { count: 7, holds: false }), Mixtapes.mixtape(2, "Canción de cuna", { count: 1, holds: true }), Mixtapes.mixtape(3, "Evening", { count: 0, holds: false })]
    }
    // A menu asked, and this is the answer.
    function offer(more, items) {
        Mixtapes.ask("album", "[7]")
        Mixtapes.asked(Mixtapes.requests, items || album, Mixtapes.offered(more))
        opened()
        Mixtapes.noted = []
    }
    function opened() {
        picker = findChild(host, "mixtapePickerLoader").item
        tryCompare(picker, "opened", true)
    }
    function part(name) { return findChild(picker.contentItem, name) }
    function every(item, ok, found) {
        found = found || []
        if (item.visible && ok(item)) found.push(item)
        for (const child of item.children || []) every(child, ok, found)
        return found
    }
    function rows() { return every(picker.contentItem, item => item.objectName === "mixtapePickerRow").sort((a, b) => a.y - b.y) }
    function named() { return rows().map(row => row.name) }
    function wrote() { return Mixtapes.noted.map(command => JSON.parse(command)) }

    function test_nothing_is_built_until_something_is_added() {
        verify(!findChild(host, "mixtapePickerLoader").active)
        offer({ title: "Kind of Blue", artist: "Miles Davis", collections: lists() })
        compare([part("mixtapePickerWhat").text, part("mixtapePickerArtist").text], ["Kind of Blue", "Miles Davis"])
        compare(named(), ["New collection", "Road", "Canción de cuna", "Evening"])
        compare(rows().map(row => row.detail), ["", "7 items", "1 item", "0 items"])
        compare(rows().map(row => row.holds), [false, false, true, false])
        compare(rows()[2].Accessible.name, "Canción de cuna, 1 item, Already added")
        verify(part("mixtapePickerSearch").editing, "the keyboard is in the search")
    }

    function test_what_is_added_is_said() {
        offer({ count: 12, collections: lists() })
        compare(part("mixtapePickerWhat").text, "12 items")
        verify(!part("mixtapePickerLeftOut").visible)
        picker.close()
        offer({ count: 1, title: "<b>One</b>\ntwo", left_out: 1, collections: lists() })
        compare(part("mixtapePickerWhat").text, "<b>One</b> two", "as it is written, on one line")
        compare(part("mixtapePickerWhat").textFormat, Text.PlainText)
        compare(part("mixtapePickerLeftOut").text, "1 will not be added: its source keeps no lasting address for it")
        picker.close()
        offer({ count: 2, left_out: 3, collections: lists() })
        compare(part("mixtapePickerLeftOut").text, "3 will not be added: their sources keep no lasting address for them")
    }

    function test_one_that_lacks_it_gets_it_as_it_was_read() {
        offer({ title: "One", collections: lists() })
        Mixtapes.answer = { added: 1 }
        const row = rows()[1]
        waitForRendering(row)
        mouseClick(row, 40, row.height / 2)
        compare(Mixtapes.noted, ['{"do":"add","id":1,"repeats":false,"items":' + album + '}'])
        tryCompare(picker, "visible", false)
    }

    function test_a_second_press_adds_nothing() {
        offer({ title: "One", collections: lists() })
        Mixtapes.answer = { added: 1 }
        const row = rows()[1]
        row.chosen()
        row.chosen()
        keyClick(Qt.Key_Return)
        compare(Mixtapes.noted.length, 1)
    }

    function test_one_that_has_it_all_asks_first() {
        offer({ title: "One", collections: lists() })
        rows()[2].chosen()
        compare(Mixtapes.noted, [])
        compare(part("mixtapePickerQuestion").text, "Already in “Canción de cuna”")
        verify(part("mixtapePickerAgain").visible)
        // Back to the list, with nothing added.
        part("mixtapePickerBack").clicked()
        verify(picker.opened)
        compare([named().length, Mixtapes.noted.length], [4, 0])
        verify(part("mixtapePickerSearch").editing)
        rows()[2].chosen()
        Mixtapes.answer = { added: 1 }
        part("mixtapePickerAgain").clicked()
        compare(Mixtapes.noted, [], "the second press of a double click is no answer")
        wait(Qt.styleHints.mouseDoubleClickInterval + 50)
        keyClick(Qt.Key_Return)
        compare(Mixtapes.noted, [], "nor is Enter, until a button has it")
        for (let i = 0; i < 4 && !part("mixtapePickerAgain").activeFocus; ++i) keyClick(Qt.Key_Tab)
        verify(part("mixtapePickerAgain").activeFocus, "Tab gets there")
        keyClick(Qt.Key_Return)
        part("mixtapePickerAgain").clicked()
        compare(Mixtapes.noted, ['{"do":"add","id":2,"repeats":true,"items":' + album + '}'])
        tryCompare(picker, "visible", false)
    }

    // The question is asked too when it was put there after the list was read.
    function test_one_that_got_it_meanwhile_asks_too() {
        offer({ title: "One", collections: lists() })
        Mixtapes.answer = { added: 0, already: 1 }
        rows()[1].chosen()
        verify(picker.opened)
        compare(part("mixtapePickerQuestion").text, "Already in “Road”")
        Mixtapes.answer = { added: 1 }
        wait(Qt.styleHints.mouseDoubleClickInterval + 50)
        part("mixtapePickerAgain").clicked()
        compare(wrote().map(one => one.repeats), [false, true])
        tryCompare(picker, "visible", false)
    }

    function test_some_that_were_there_are_counted() {
        offer({ count: 12, collections: lists() })
        Mixtapes.answer = { added: 9, already: 3 }
        rows()[1].chosen()
        verify(picker.opened)
        compare([part("mixtapePickerDone").text, part("mixtapePickerAdded").text], ["Added to “Road”", "9 items added"])
        compare(part("mixtapePickerAlready").text, "3 were already there")
        part("mixtapePickerClose").clicked()
        tryCompare(picker, "visible", false)
        offer({ count: 2, collections: lists() })
        Mixtapes.answer = { added: 1, already: 1 }
        rows()[1].chosen()
        compare(part("mixtapePickerAdded").text, "1 item added")
        compare(part("mixtapePickerAlready").text, "1 was already there")
        keyClick(Qt.Key_Return)
        tryCompare(picker, "visible", false, 1000, "Enter closes it")
        compare(wrote().length, 1)
    }

    function test_a_new_one_is_named_and_gets_it() {
        offer({ title: "One", collections: lists() })
        part("mixtapePickerSearch").text = "Say \"hi\" \\ "
        compare(named(), ["New collection"])
        compare(part("mixtapePickerNone").text, "No results found")
        keyClick(Qt.Key_Return)
        const name = part("mixtapePickerName")
        tryCompare(name, "editing", true)
        compare(name.text, "Say \"hi\" \\", "what was sought is its name to begin with")
        name.text = "  "
        verify(!part("mixtapePickerCreate").enabled)
        keyClick(Qt.Key_Return)
        compare(Mixtapes.noted, [])
        name.text = "Say \"hi\" \\"
        Mixtapes.answer = { added: 1 }
        keyClick(Qt.Key_Return)
        part("mixtapePickerCreate").clicked()
        compare(Mixtapes.noted, ['{"do":"create","name":"Say \\"hi\\" \\\\","items":' + album + '}'])
        tryCompare(picker, "visible", false)
    }

    function test_with_none_there_is_only_a_new_one() {
        offer({ title: "One", collections: [] })
        compare(named(), ["New collection"])
        verify(!part("mixtapePickerSearch").visible)
        compare(part("mixtapePickerNone").text, "No collections yet")
        // The key that chose the menu's entry, held, chooses nothing here.
        compare(picker.current, -1)
        keyClick(Qt.Key_Return)
        verify(!part("mixtapePickerName").visible)
        keyClick(Qt.Key_Down)
        keyClick(Qt.Key_Return)
        tryCompare(part("mixtapePickerName"), "editing", true)
    }

    function test_what_fails_stays_with_what_was_typed() {
        offer({ title: "One", collections: lists() })
        part("mixtapePickerSearch").text = "road"
        Mixtapes.failure = "The collection could not be saved: it is locked"
        rows()[1].chosen()
        verify(picker.opened)
        compare(part("mixtapePickerError").text, Mixtapes.failure)
        compare([part("mixtapePickerSearch").text, named()], ["road", ["New collection", "Road"]])
        // Again, now that it can.
        Mixtapes.failure = ""
        Mixtapes.answer = { added: 1 }
        rows()[1].chosen()
        compare(wrote().length, 2)
        tryCompare(picker, "visible", false)

        offer({ title: "One", collections: lists() })
        verify(!part("mixtapePickerError").visible)
        rows()[0].chosen()
        part("mixtapePickerName").text = "Nights"
        Mixtapes.failure = "The collection could not be saved: it is locked"
        part("mixtapePickerCreate").clicked()
        verify(picker.opened)
        compare([part("mixtapePickerName").text, part("mixtapePickerError").text], ["Nights", Mixtapes.failure])
    }

    function test_what_cannot_be_kept_says_why_and_offers_nothing() {
        const why = "This source does not keep a lasting address for it, so it cannot be in a collection."
        offer({ count: 0, collections: [], error: why }, "[]")
        compare(part("mixtapePickerError").text, why)
        compare(rows().length, 0)
        verify(!part("mixtapePickerSearch").visible && !part("mixtapePickerNone").visible)
        part("mixtapePickerClose").clicked()
        tryCompare(picker, "visible", false)
        compare(Mixtapes.noted, [])
    }

    function test_the_search_minds_no_accents() {
        offer({ title: "One", collections: lists() })
        const height = picker.height
        part("mixtapePickerSearch").text = "CANCION"
        compare(named(), ["New collection", "Canción de cuna"])
        compare(picker.height, height, "it does not jump while one types")
        compare(picker.current, 1, "Enter takes the first that is found")
        part("mixtapePickerSearch").text = ""
        compare(picker.current, -1)
    }

    function test_the_keyboard_goes_through_it() {
        offer({ title: "One", collections: lists() })
        compare(picker.current, -1)
        keyClick(Qt.Key_Down)
        keyClick(Qt.Key_Down)
        compare(rows().map(row => row.current), [false, true, false, false])
        for (let i = 0; i < 9; ++i) keyClick(Qt.Key_Down)
        compare(picker.current, 3)
        for (let i = 0; i < 9; ++i) keyClick(Qt.Key_Up)
        compare(picker.current, 0)
        keyClick(Qt.Key_Down)
        Mixtapes.answer = { added: 1 }
        keyClick(Qt.Key_Return)
        compare(wrote().map(one => one.id), [1])
        tryCompare(picker, "visible", false)
    }

    function test_many_scroll_and_the_keys_take_the_list_with_them() {
        offer({ title: "One", collections: Array.from({ length: 400 }, (_, i) => Mixtapes.mixtape(i + 1, "B" + (i + 1), { holds: false })) })
        const list = part("mixtapePickerList")
        verify(list.height <= Metrics.playlistChoiceList && picker.height < test.height)
        verify(rows().length < 40, "only those in sight are built")
        for (let i = 0; i < 60; ++i) keyClick(Qt.Key_Down)
        compare(picker.current, 59)
        tryVerify(() => rows().some(row => row.current && row.name === "B59" && row.mapToItem(list, 0, 0).y >= 0 && row.mapToItem(list, 0, row.height).y <= list.height + 1))
    }

    function test_escape_closes_it_from_wherever_it_is() {
        const parts = [() => {}, () => { part("mixtapePickerSearch").text = "road" }, () => rows()[0].chosen(), () => rows()[2].chosen()]
        for (const go of parts) {
            offer({ title: "One", collections: lists() })
            go()
            wait(0)
            keyClick(Qt.Key_Escape)
            tryCompare(picker, "visible", false)
        }
        compare(Mixtapes.noted, [])
        offer({ title: "One", collections: lists() })
        compare([part("mixtapePickerSearch").text, named().length], ["", 4], "it opens as new")
    }

    function test_a_long_read_says_so() {
        Mixtapes.ask("tracks", "[1,2]")
        opened()
        verify(part("mixtapePickerLoading").visible)
        compare(rows().length, 0)
        keyClick(Qt.Key_Return)
        Mixtapes.asked(Mixtapes.requests, album, Mixtapes.offered({ count: 2, collections: lists() }))
        verify(!part("mixtapePickerLoading").visible)
        compare(named().length, 4)
        tryCompare(part("mixtapePickerSearch"), "editing", true)
        compare(Mixtapes.noted, ["ask:tracks:[1,2]"])
    }

    function test_a_late_answer_opens_and_changes_nothing() {
        Mixtapes.ask("tracks", "[1,2]")
        opened()
        const late = Mixtapes.requests
        picker.close()
        tryCompare(picker, "visible", false)
        Mixtapes.asked(late, album, Mixtapes.offered({ collections: lists() }))
        wait(0)
        verify(!picker.visible, "it was closed before the answer came")

        // Of two, only the last one asked is answered.
        Mixtapes.ask("album", "[1]")
        Mixtapes.ask("album", "[2]")
        Mixtapes.asked(Mixtapes.requests - 1, '[{"kind":"album","title":"earlier"}]', Mixtapes.offered({ title: "Earlier", collections: lists() }))
        verify(!picker.opened)
        Mixtapes.asked(Mixtapes.requests, album, Mixtapes.offered({ title: "Last", collections: lists() }))
        opened()
        compare(part("mixtapePickerWhat").text, "Last")
        Mixtapes.asked(Mixtapes.requests - 1, "[]", Mixtapes.offered({ title: "Earlier", collections: [] }))
        compare(part("mixtapePickerWhat").text, "Last")
        Mixtapes.noted = []
        rows()[1].chosen()
        compare(Mixtapes.noted, ['{"do":"add","id":1,"repeats":false,"items":' + album + '}'])
    }

    function test_names_are_told_as_they_are() {
        const odd = "<i>Say</i> \"hi\" \\ {}"
        offer({ title: "One", collections: [Mixtapes.mixtape(1, odd, { holds: true })] })
        compare(named()[1], odd)
        rows()[1].chosen()
        compare(part("mixtapePickerQuestion").text, "Already in “" + odd + "”")
        compare(part("mixtapePickerQuestion").textFormat, Text.PlainText)
    }
}
