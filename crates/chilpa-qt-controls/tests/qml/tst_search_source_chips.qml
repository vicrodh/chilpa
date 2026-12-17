import QtQuick
import QtTest
import app.chilpa
import app.chilpa.controls
import "../../qml/Components"

TestCase {
    name: "SearchSourceChips"
    when: windowShown
    visible: true
    width: 700
    height: 200

    SearchModel { id: model }
    SearchFilters { id: filters; search: model; width: 600; panels: [{id: "finds", name: "Finds", searches: true}, {id: "draws", name: "Draws", searches: false}] }

    // A visualizer has a place in the sidebar but nothing to find: only
    // the sources a search asks get a chip.
    function test_only_the_sources_a_search_asks_get_a_chip() {
        const names = []
        const walk = node => { if (node.modelData !== undefined && node.text !== undefined) names.push(node.text); for (const child of node.children || []) walk(child) }
        tryVerify(() => { names.length = 0; walk(filters); return names.indexOf("Finds") >= 0 })
        verify(names.indexOf("Draws") < 0, "a source with nothing to find gets no chip")
    }
}
