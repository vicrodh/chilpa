import QtQuick
import QtTest
import app.chilpa
import "../../qml/Patterns"

// The labels of an artist: a link to each, in the library and in a source,
// and no section where nobody says them.
TestCase {
    id: test
    name: "ArtistLabels"
    when: windowShown
    visible: true
    width: 400
    height: 500

    Component { id: maker; ArtistNetwork { height: 480 } }

    function row(panel, name) {
        const walk = item => {
            for (const child of item.children) {
                if (child.name === name && child.navigable !== undefined) return child
                const found = walk(child)
                if (found) return found
            }
            return null
        }
        return walk(panel)
    }
    function shown(document) {
        const panel = createTemporaryObject(maker, test, { document: document })
        waitForRendering(panel)
        return panel
    }
    function labels(items) { return [{ role: "labels", items: items }] }

    function init() { Navigation.went = [] }

    function test_the_library_s_label_opens_its_page_by_name() {
        const panel = shown({ local: true, header: { title: "Exodus" }, shelves: labels([{ title: "Nuclear \"Blast\"" }]) })
        verify(findChild(panel, "artistLabels").visible)
        mouseClick(row(panel, "Nuclear \"Blast\""))
        compare(Navigation.went, ["labels", JSON.stringify({ kind: "label", name: "Nuclear \"Blast\"" })])
    }
    function test_a_source_s_label_opens_there() {
        const panel = shown({ header: { title: "Exodus", plugin: "example" }, shelves: labels([{ title: "Combat", ref: "label:9" }]) })
        mouseClick(row(panel, "Combat"))
        compare(Navigation.went, ["source", "example native:label:9"])
    }
    function test_without_labels_there_is_no_section() {
        verify(!findChild(shown({ header: { title: "Exodus", plugin: "example" }, shelves: [] }), "artistLabels").visible)
    }
}
