import QtQuick
import QtTest
import "../../qml/Components"

// The field is clipped to its box, and the box seldom sits on whole pixels: a page
// header's height follows its text. Where an edge lands on half a pixel, a GPU can
// keep the next row inside the clip while the shades drawn to the edge leave it out,
// and that row shows the cover's raw colors under the header (measured on Intel Arc
// in a nested compositor; the software renderer these tests use rasterizes it the
// other way). So every shade reaches past each edge and the clip alone ends them.
TestCase {
    id: test
    name: "AlbumHeaderBackground"
    when: windowShown
    visible: true
    width: 480; height: 240

    Component { id: fieldFactory; AlbumHeaderBackground { mode: "full" } }

    function shades(item, into) {
        for (const child of item.children) {
            // A Rectangle: a flat or graded layer drawn over the cover.
            if (child.radius !== undefined && child.color !== undefined) into.push(child)
            shades(child, into)
        }
        return into
    }

    function test_every_shade_reaches_past_the_clipped_edges_data() {
        return [{tag: "whole", x: 0, y: 0, width: 400, height: 150},
                {tag: "half", x: 0.5, y: 10.5, width: 400.5, height: 150.5},
                {tag: "quarter", x: 3.25, y: 10.25, width: 400.25, height: 150.25}]
    }
    function test_every_shade_reaches_past_the_clipped_edges(data) {
        const field = createTemporaryObject(fieldFactory, test, {x: data.x, y: data.y, width: data.width, height: data.height})
        verify(field.clip, "the field must stay clipped to its box")
        const layers = shades(field, [])
        verify(layers.length >= 4, "the base, the dim and the two fades: " + layers.length)
        for (const layer of layers) {
            const at = layer.mapToItem(field, 0, 0)
            verify(at.x <= -1 && at.y <= -1, "a shade starts inside the clip: " + at.x + "," + at.y)
            verify(at.x + layer.width >= field.width + 1, "a shade stops at the right edge: " + (at.x + layer.width) + " of " + field.width)
            verify(at.y + layer.height >= field.height + 1, "a shade stops at the bottom edge: " + (at.y + layer.height) + " of " + field.height)
        }
    }
}
