import QtQuick
import QtTest
import app.chilpa
import "../../qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// Under a floating player the grid's thumb stops above it, and the last row
// still scrolls clear; a grid that ends elsewhere keeps its whole track.
TestCase {
    name: "AlbumScrollbarClearance"
    when: windowShown
    visible: true
    width: 900; height: 600
    AlbumGridModel { id: records; albums: 200; Component.onCompleted: { for (let i = 0; i < 40; ++i) append({ first: i * 5, span: 5, group: "", revision: 0 }) } }
    AlbumGrid { id: grid; anchors.fill: parent; fixedColumns: 5; model: records; bottomInset: Metrics.contentBottom }
    function cleanup() { Metrics.playerSpace = Metrics.playerHeight; grid.bottomInset = Metrics.contentBottom }
    function test_the_thumb_stops_above_the_player_data() {
        return [{ tag: "floating", space: 70, inset: 120, less: 76 }, { tag: "tall", space: 105, inset: 120, less: 111 },
                { tag: "docked", space: 0, inset: 120, less: 0 }, { tag: "ends above", space: 70, inset: 8, less: 0 }]
    }
    function test_the_thumb_stops_above_the_player(data) {
        Metrics.playerSpace = data.space
        grid.bottomInset = data.inset
        const bar = findChild(grid, "albumVerticalScrollBar")
        verify(bar !== null)
        tryCompare(bar, "height", grid.height - data.less)
    }
}
