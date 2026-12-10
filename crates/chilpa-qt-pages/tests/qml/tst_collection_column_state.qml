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
        compare(state.labels, { a: "Alpha", b: "Beta" })
        state.apply("label", ["b"], null)
        compare(state.labels, { b: "Beta" })
        state.remove("label")
        compare(state.labels, {})
    }

    function test_a_value_that_does_not_parse_is_ignored() {
        SettingsModel.keep("ui.source.fixture.collection.columns saved", "{not json")
        compare(make({ plugin: "fixture", base: "saved" }).filtered, false)
        SettingsModel.keep("ui.source.fixture.collection.columns saved", "[1]")
        compare(make({ plugin: "fixture", base: "saved" }).filtered, false)
    }
}
