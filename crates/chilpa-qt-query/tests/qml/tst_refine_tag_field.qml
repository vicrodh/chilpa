import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.query
import "../../qml/Components"
import "../../qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme" as Kit

// A tag is a field of its own in Refine: offered after the genre, named on
// its chips, picked from a list of names, and "has none" says no tag.
TestCase {
    name: "RefineTagField"
    when: windowShown
    visible: true
    width: 600
    height: 400

    ValuePicker { id: picker; width: 500; field: "tag" }

    function test_a_tag_is_a_field_after_the_genre() {
        compare(RefineText.order.indexOf("tag"), RefineText.order.indexOf("genre") + 1)
        compare(RefineText.field("tag"), "Chilpa tags")
        compare(RefineText.glyph("tag"), Kit.Icons.tag)
    }

    function test_a_tag_chip_says_its_names() {
        compare(RefineText.summary({ field: "tag", kind: "list", negated: false, values: ["Night drive", "Rain"] }), "Night drive, Rain")
        verify(RefineText.noneFields.indexOf("tag") >= 0)
        compare(RefineText.noneLabel("tag"), "No tag")
    }

    function test_tags_are_picked_from_a_list() {
        verify(picker.isList)
    }
}
