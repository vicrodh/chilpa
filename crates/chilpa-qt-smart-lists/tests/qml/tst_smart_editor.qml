import QtQuick
import QtTest
import app.chilpa.smart.lists
import "../../qml/Patterns"
import "../../qml/Components"
import "../../qml/Theme/SmartText.js" as SmartText

// The editor of smart playlists: rules are added, changed and taken out;
// each operator asks for its own kind of value; what is chosen is counted
// once the typing rests; and what is saved is what is on screen.
TestCase {
    id: test
    name: "SmartEditor"
    when: windowShown
    visible: true
    width: 1000
    height: 900

    SmartPlaylistEditor { id: editor }
    SignalSpy { id: saved; target: editor; signalName: "saved" }

    function piece(name) { return findChild(editor.contentItem, name) }
    function all(name) {
        const found = []
        const walk = item => { if (item.objectName === name && item.visible) found.push(item); for (const child of item.children) walk(child) }
        walk(editor.contentItem)
        return found
    }
    function init() {
        SmartLists.asked = []
        SmartLists.answer = '{"id": 9, "error": ""}'
        SmartLists.kept = ({})
        saved.clear()
    }
    function cleanup() { editor.close(); tryCompare(editor, "visible", false) }
    function fresh() { editor.show(0, ""); tryCompare(editor, "opened", true) }

    function test_a_rule_is_added_written_and_saved() {
        fresh()
        verify(!piece("smartSave").enabled, "a list needs a name")
        piece("smartName").text = "Evening"
        piece("smartAddRule").clicked()
        const words = all("smartWords")[0]
        words.focusInput()
        keyClick(Qt.Key_J); keyClick(Qt.Key_A)
        verify(words.editing, "the field keeps the keyboard while its rule changes")
        compare(editor.rules.root.rules[0].value, { type: "text", value: "ja" })
        tryVerify(() => SmartLists.asked.indexOf("names:genre:ja") >= 0)
        SmartLists.namesFound("genre", "ja", '["Jazz"]')
        tryVerify(() => all("smartOffered").length === 1)
        all("smartOffered")[0].clicked()
        compare(editor.rules.root.rules[0].value.value, "Jazz")
        compare(words.text, "Jazz")
        piece("smartSave").clicked()
        compare(SmartLists.written.name, "Evening")
        compare(SmartLists.written.rules.root.rules[0], { kind: "condition", field: "genre", op: "is", value: { type: "text", value: "Jazz" } })
        compare(saved.count, 1)
        compare(saved.signalArguments[0][0], 9)
    }

    function test_the_count_waits_for_the_typing_and_ends_with_the_editor() {
        fresh()
        SmartLists.asked = []
        for (let i = 0; i < 4; ++i) editor.change({ sort: { field: "random", direction: "asc" } })
        verify(SmartLists.asked.indexOf("preview") < 0)
        tryVerify(() => SmartLists.asked.indexOf("preview") >= 0)
        compare(SmartLists.asked.filter(one => one === "preview").length, 1, "one count for four changes")
        SmartLists.previewed('{"matched": 12, "error": "", "empty": ""}')
        compare(piece("smartCount").text, "12 tracks match")
        editor.close()
        tryVerify(() => SmartLists.asked.indexOf("dropPreview") >= 0)
    }

    function test_an_operator_brings_a_value_of_its_kind() {
        fresh()
        piece("smartAddRule").clicked()
        const field = all("smartField")[0]
        const rule = () => editor.rules.root.rules[0]
        field.picked("year")
        compare(rule().value, { type: "int", value: new Date().getFullYear() })
        all("smartOperator")[0].picked("between")
        compare(rule().value.type, "int_range")
        compare(all("smartNumber").length, 2)
        field.picked("quality")
        compare(rule().value, { type: "text", value: "cd" })
        all("smartOperator")[0].picked("in")
        all("smartChoiceChip")[1].clicked()
        compare(rule().value, { type: "text_list", value: ["hires"] })
        field.picked("genre")
        all("smartOperator")[0].picked("is_empty")
        compare(rule().value, { type: "none" })
        compare(all("smartWords").length, 0)
    }

    function test_groups_go_one_level_down_and_deeper_ones_are_kept() {
        fresh()
        piece("smartAddGroup").clicked()
        tryCompare(all("smartRule"), "length", 1)
        compare(all("smartAddGroup").length, 1, "the inner group takes no other")
        compare(all("smartAddRule").length, 2)
        all("smartMode")[1].activated(2)
        compare(editor.rules.root.rules[0].match_mode, "none")
        const leaf = { kind: "condition", field: "genre", op: "is", value: { type: "text", value: "Jazz" } }
        const deep = { kind: "group", match_mode: "all", rules: [leaf, leaf] }
        editor.show(0, JSON.stringify({ version: 1, root: { match_mode: "all", rules: [{ kind: "group", match_mode: "any", rules: [leaf, deep] }] } }))
        tryCompare(all("smartDeep"), "length", 1)
        verify(all("smartDeep")[0].text.indexOf("2 rules") === 0)
        all("smartMode")[0].activated(1)
        compare(editor.rules.root.rules[0].rules[1], deep, "kept as it came")
        all("smartRemoveGroup")[0].clicked()
        compare(editor.rules.root.rules.length, 0)
    }

    function test_a_rule_in_the_middle_leaves_and_the_rest_stay_theirs() {
        const rule = year => ({ kind: "condition", field: "year", op: "eq", value: { type: "int", value: year } })
        editor.show(0, JSON.stringify({ version: 1, root: { match_mode: "all", rules: [rule(1960), rule(1970), rule(1980)] } }))
        tryCompare(all("smartRule"), "length", 3)
        all("smartRemoveRule")[1].clicked()
        tryCompare(all("smartRule"), "length", 2)
        compare(all("smartNumber").map(field => field.text), ["1960", "1980"])
    }

    function test_a_template_fills_the_rules_and_the_bounds_are_kept() {
        fresh()
        piece("smartTemplates").picked("recent")
        compare(piece("smartName").text, "Recently added")
        compare(editor.rules.root.rules[0].field, "added_at")
        piece("smartLimited").toggled(true)
        compare(editor.rules.limit, { kind: { type: "tracks", value: 100 } })
        piece("smartSpread").toggled(true)
        compare(editor.rules.limit.max_per_artist, 3)
        piece("smartSort").picked("random")
        verify(!piece("smartDirection").visible, "chance has no direction")
        piece("smartLimited").toggled(false)
        piece("smartSave").clicked()
        verify(!SmartLists.written.rules.limit)
        compare(SmartLists.written.rules.sort.field, "random")
    }

    function test_a_kept_list_opens_with_its_rules_and_an_unreadable_one_is_not_edited() {
        SmartLists.kept = { 4: { id: 4, name: "Old ones", description: "mine", error: "", definition: { version: 1, root: { match_mode: "all", rules: [] }, sort: { field: "artist", direction: "desc" }, source_scope: { type: "include", value: ["local:default"] } } },
            5: { id: 5, name: "Later", description: "", error: "A newer Chilpa wrote these rules", definition: null } }
        editor.show(4, "")
        tryCompare(editor, "opened", true)
        verify(!piece("smartTemplates").visible)
        piece("smartSave").clicked()
        compare(SmartLists.written.id, 4)
        compare(SmartLists.written.description, "mine")
        compare(SmartLists.written.rules.source_scope, { type: "include", value: ["local:default"] }, "what the editor does not show is kept")
        editor.show(5, "")
        verify(!piece("smartSave").visible)
        verify(!piece("smartRoot").visible)
        compare(piece("smartCount").text, "A newer Chilpa wrote these rules")
    }

    function test_a_name_left_typed_among_suggestions_is_saved() {
        editor.show(0, JSON.stringify({ version: 1, root: { match_mode: "all", rules: [{ kind: "condition", field: "genre", op: "in", value: { type: "text_list", value: ["Soul"] } }] } }))
        tryCompare(all("smartWords"), "length", 1)
        piece("smartName").text = "Two"
        const words = all("smartWords")[0]
        words.focusInput()
        keyClick(Qt.Key_J)
        SmartLists.namesFound("genre", "j", '["jazz", "jungle"]')
        tryVerify(() => all("smartOffered").length === 2)
        piece("smartSave").clicked()
        compare(SmartLists.written.rules.root.rules[0].value.value, ["Soul", "j"])
    }

    function test_a_day_typed_after_leaves_that_day_out() {
        editor.show(0, JSON.stringify({ version: 1, root: { match_mode: "all", rules: [{ kind: "condition", field: "added_at", op: "after", value: { type: "int", value: 0 } }] } }))
        tryCompare(all("smartNumber"), "length", 1)
        const field = all("smartNumber")[0]
        field.focusInput()
        for (const c of "2026-01-05") keyClick(c)
        const typed = editor.rules.root.rules[0].value.value
        compare(typed, SmartText.dayEnd(SmartText.read("date", "2026-01-05")))
    }

    function test_an_exact_genre_can_ask_for_none_and_a_rule_not_offered_is_kept_unseen() {
        const stars = { kind: "condition", field: "track_rating", op: "eq", value: { type: "int", value: 5 } }
        editor.show(0, JSON.stringify({ version: 1, root: { match_mode: "all", rules: [stars, { kind: "condition", field: "genre", op: "is", exact: true, value: { type: "text", value: "dnb" } }] } }))
        tryVerify(() => all("smartRule").length > 0)
        compare(all("smartOperator").length, 1, "the rule about stars has no row")
        all("smartOperator")[0].picked("is_empty")
        compare(editor.rules.root.rules, [stars, { kind: "condition", field: "genre", op: "is_empty", value: { type: "none" } }])
    }

    function test_a_refusal_stays_in_the_editor() {
        fresh()
        piece("smartName").text = "X"
        SmartLists.answer = '{"id": 0, "error": "No room"}'
        piece("smartSave").clicked()
        verify(editor.opened)
        compare(piece("smartCount").text, "No room")
        compare(saved.count, 0)
    }

    function test_numbers_are_read_as_they_are_said() {
        compare(SmartText.read("length", "3:30"), 210)
        compare(SmartText.read("length", "4"), 240)
        compare(SmartText.written("length", 65), "1:05")
        compare(SmartText.read("rate", "44.1"), 44100)
        compare(SmartText.read("rate", "44,1"), 44100)
        compare(SmartText.read("rate", "96000"), 96000)
        compare(SmartText.read("int", "3.5"), null)
        compare(SmartText.read("float", "120.5"), 120.5)
        compare(SmartText.read("date", "2026-02-30"), null)
        const day = SmartText.read("date", "2026-12-22")
        compare(SmartText.written("date", day), "2026-12-22")
        compare(SmartText.written("date", SmartText.dayEnd(day)), "2026-12-22")
        compare(SmartText.carried({ type: "int", value: day }, "date", "date", "added_at", "after", []).value, SmartText.dayEnd(day), "after a day leaves the day out")
    }
}
