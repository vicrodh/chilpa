import QtQuick
import QtTest
import app.chilpa
import "../../qml/Components"

TestCase {
    id: test
    name: "CollectionColumnState"
    when: windowShown

    Component { id: factory; CollectionColumnState {} }

    function init() { SettingsModel.preferences = {} }
    function make(props) { return createTemporaryObject(factory, test, props) }

    function test_filters_come_back_after_leaving() {
        const first = make({ plugin: "fixture", base: "saved" })
        compare(first.filtered, false)
        first.apply("label", ["Blue Note"], { "Blue Note": "Blue Note" })
        first.apply("favorite", true, null)
        compare(first.filtered, true)
        first.destroy()
        const again = make({ plugin: "fixture", base: "saved" })
        compare(again.filters, { label: ["Blue Note"], favorite: true })
        compare(again.filtered, true)
    }

    function test_each_view_keeps_its_own() {
        make({ plugin: "fixture", base: "saved" }).apply("year", ["1999"], null)
        compare(make({ plugin: "fixture", base: "other" }).filtered, false)
        compare(make({ plugin: "another", base: "saved" }).filtered, false)
        verify(SettingsModel.kept("ui.source.fixture.collection.columns saved") !== "")
    }

    function test_a_cleared_filter_stays_cleared() {
        const first = make({ plugin: "fixture", base: "saved" })
        first.apply("year", ["1999"], null)
        first.apply("kind", ["album"], null)
        first.remove("year")
        compare(first.filters, { kind: ["album"] })
        first.apply("kind", [], null)
        compare(first.filtered, false)
        first.apply("kind", ["album"], null)
        first.clear()
        compare(first.filtered, false)
        compare(make({ plugin: "fixture", base: "saved" }).filtered, false)
    }

    function test_an_empty_selection_removes_the_field() {
        const state = make({ plugin: "fixture", base: "saved" })
        state.apply("year", ["1999"], null)
        state.apply("year", null, null)
        compare(state.filters, {})
    }

    function test_labels_follow_the_selection() {
        const state = make({ plugin: "fixture", base: "saved" })
        state.apply("label", ["a", "b"], { a: "Alpha", b: "Beta" })
        compare(state.labels, { label: { a: "Alpha", b: "Beta" } })
        state.apply("label", ["b"], null)
        compare(state.labels, { label: { b: "Beta" } })
        state.remove("label")
        compare(state.labels, {})
    }

    function test_the_same_key_under_two_fields_keeps_two_names() {
        const state = make({ plugin: "fixture", base: "saved" })
        state.apply("year", ["1999"], { "1999": "Year 1999" })
        state.apply("label", ["1999"], { "1999": "Label 1999" })
        compare(state.labels, { year: { "1999": "Year 1999" }, label: { "1999": "Label 1999" } })
        compare(make({ plugin: "fixture", base: "saved" }).labels, state.labels)
    }

    function test_the_old_flat_labels_are_ignored() {
        SettingsModel.keep("ui.source.fixture.collection.column labels saved", '{"a":"Alpha"}')
        compare(make({ plugin: "fixture", base: "saved" }).labels, {})
    }

    function test_without_a_plugin_or_base_nothing_is_read_or_written() {
        for (const props of [{ plugin: "", base: "x" }, { plugin: "fixture", base: "" }]) {
            const state = make(props)
            state.apply("year", ["1999"], { "1999": "1999" })
            compare(state.filters, { year: ["1999"] })
            state.remove("year")
            state.apply("year", ["2000"], null)
            state.clear()
            compare(Object.keys(SettingsModel.preferences).length, 0, "no keep call")
        }
    }

    function test_reading_never_writes() {
        make({ plugin: "fixture", base: "saved" })
        compare(Object.keys(SettingsModel.preferences).length, 0)
        make({ plugin: "fixture", base: "saved" }).apply("year", ["1999"], null)
        const before = JSON.stringify(SettingsModel.preferences)
        make({ plugin: "fixture", base: "saved" })
        compare(JSON.stringify(SettingsModel.preferences), before)
    }

    function test_a_base_with_spaces_and_dots_round_trips() {
        const base = "my list. v2 / a.b"
        make({ plugin: "fixture", base: base }).apply("year", ["1999"], null)
        compare(make({ plugin: "fixture", base: base }).filters, { year: ["1999"] })
    }

    function test_changing_the_view_in_place_reloads_and_never_writes_the_old_filters() {
        const state = make({ plugin: "fixture", base: "a" })
        state.apply("year", ["1999"], null)
        state.base = "b"
        compare(state.filters, {})
        compare(state.filtered, false)
        state.apply("kind", ["album"], null)
        compare(SettingsModel.kept("ui.source.fixture.collection.columns a"), '{"year":["1999"]}')
        compare(SettingsModel.kept("ui.source.fixture.collection.columns b"), '{"kind":["album"]}')
        state.base = "a"
        compare(state.filters, { year: ["1999"] })
        state.plugin = "another"
        compare(state.filters, {})
        compare(SettingsModel.kept("ui.source.another.collection.columns a"), "")
    }

    function test_a_list_from_native_code_is_normalized() {
        const state = make({ plugin: "fixture", base: "saved" })
        // An array-like that is not a JS Array stands in for a sequence wrapper.
        const like = { length: 2, 0: "x", 1: "y" }
        state.apply("label", like, { x: "X", y: "Y" })
        verify(Array.isArray(state.filters.label))
        compare(state.filters, { label: ["x", "y"] })
        compare(state.filtered, true)
        compare(SettingsModel.kept("ui.source.fixture.collection.columns saved"), '{"label":["x","y"]}')
        compare(state.labels, { label: { x: "X", y: "Y" } })
        state.apply("label", { length: 0 }, null)
        compare(state.filters, {})
    }

    function test_a_value_that_does_not_parse_is_ignored() {
        SettingsModel.keep("ui.source.fixture.collection.columns saved", "{not json")
        compare(make({ plugin: "fixture", base: "saved" }).filtered, false)
        SettingsModel.keep("ui.source.fixture.collection.columns saved", "[1]")
        compare(make({ plugin: "fixture", base: "saved" }).filtered, false)
    }
}
