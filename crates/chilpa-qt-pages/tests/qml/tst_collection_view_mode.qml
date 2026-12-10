import QtQuick
import QtTest
import app.chilpa
import "../../qml/Components"

TestCase {
    id: test
    name: "CollectionViewMode"
    when: windowShown

    Component { id: factory; CollectionViewMode {} }

    function init() { SettingsModel.preferences = {} }
    function make(props) { return createTemporaryObject(factory, test, props) }

    function test_the_mode_of_a_view_data() {
        return [
            { tag: "track", kinds: ["track"], shape: "list", mode: "list", rowKind: "track" },
            { tag: "album", kinds: ["album"], shape: "both", mode: "grid", rowKind: "release" },
            { tag: "playlist", kinds: ["playlist"], shape: "both", mode: "grid", rowKind: "playlist" },
            { tag: "mixed", kinds: ["album", "track", "artist"], shape: "both", mode: "grid", rowKind: "feed" },
            { tag: "artist", kinds: ["artist"], shape: "grid", mode: "grid", rowKind: "feed" },
            { tag: "award", kinds: ["award"], shape: "grid", mode: "grid", rowKind: "feed" }
        ]
    }
    function test_the_mode_of_a_view(data) {
        const view = make({ plugin: "fixture", base: "saved", kinds: data.kinds })
        compare(view.shape, data.shape)
        compare(view.mode, data.mode)
        compare(view.rowKind, data.rowKind)
    }

    function test_a_toggle_is_kept_per_view() {
        const first = make({ plugin: "fixture", base: "saved", kinds: ["album"] })
        compare(first.mode, "grid")
        first.toggle()
        compare(first.mode, "list")
        compare(SettingsModel.kept("ui.source.fixture.collection.view saved"), "list")
        compare(make({ plugin: "fixture", base: "saved", kinds: ["album"] }).mode, "list")
        compare(make({ plugin: "fixture", base: "other", kinds: ["album"] }).mode, "grid")
        compare(make({ plugin: "another", base: "saved", kinds: ["album"] }).mode, "grid")
    }

    function test_a_toggle_does_nothing_on_a_fixed_shape() {
        const view = make({ plugin: "fixture", base: "saved", kinds: ["track"] })
        view.toggle()
        compare(view.mode, "list")
        compare(SettingsModel.kept("ui.source.fixture.collection.view saved"), "")
    }

    function test_without_kinds_the_first_rows_decide_once() {
        const first = make({ plugin: "fixture", base: "saved", sample: ["track", "track"] })
        compare(first.shape, "list")
        compare(SettingsModel.kept("ui.source.fixture.collection.shape saved"), "track")
        const second = make({ plugin: "fixture", base: "saved", sample: ["album"] })
        compare(second.shape, "list")
    }

    function test_the_sample_can_arrive_later() {
        const view = make({ plugin: "fixture", base: "saved" })
        compare(view.shape, "both")
        view.sample = ["artist"]
        compare(view.shape, "grid")
    }

    function test_kinds_win_over_a_sample() {
        const view = make({ plugin: "fixture", base: "saved", kinds: ["album", "track"], sample: ["track"] })
        compare(view.shape, "both")
        compare(SettingsModel.kept("ui.source.fixture.collection.shape saved"), "")
    }

    function test_a_sample_is_asked_for_until_the_shape_is_known() {
        const view = make({ plugin: "fixture", base: "saved" })
        compare(view.needsSample, true)
        view.sample = ["track"]
        compare(view.needsSample, false)
        compare(make({ plugin: "fixture", base: "saved" }).needsSample, false)
        compare(make({ plugin: "fixture", base: "fresh", kinds: ["album"] }).needsSample, false)
        compare(make({ plugin: "fixture", base: "fresh2", kinds: [] }).needsSample, true)
    }

    function test_a_filtered_page_never_decides_the_shape() {
        const view = make({ plugin: "fixture", base: "saved", filters: { favorites: true, text: "" } })
        view.sample = ["track", "track"]
        compare(view.unfiltered, false)
        compare(view.shape, "both", "a filtered sample does not make a fixed list")
        compare(view.rowKind, "feed", "nor draws its rows on track columns")
        compare(view.needsSample, false, "a filtered page asks for no sample")
        compare(SettingsModel.kept("ui.source.fixture.collection.shape saved"), "")
        view.filters = { favorites: false, text: "" }
        compare(view.needsSample, true, "cleared filters ask for their own rows")
        view.sample = ["album", "track"]
        compare(view.shape, "both")
        compare(SettingsModel.kept("ui.source.fixture.collection.shape saved"), "album,track")
    }

    function test_what_counts_as_unfiltered_data() {
        return [
            { tag: "none", filters: undefined, unfiltered: true },
            { tag: "empty", filters: {}, unfiltered: true },
            { tag: "cleared", filters: { favorites: false, text: "", tags: [], kind: null }, unfiltered: true },
            { tag: "toggle on", filters: { favorites: true }, unfiltered: false },
            { tag: "text", filters: { text: "a" }, unfiltered: false },
            { tag: "choice", filters: { membership: "saved" }, unfiltered: false },
            { tag: "list", filters: { tags: ["rock"] }, unfiltered: false }
        ]
    }
    function test_what_counts_as_unfiltered(data) {
        compare(make({ plugin: "fixture", base: "saved", filters: data.filters }).unfiltered, data.unfiltered)
    }
}
