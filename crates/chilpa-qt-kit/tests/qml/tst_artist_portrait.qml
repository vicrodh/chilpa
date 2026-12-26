import QtQuick
import QtTest
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

TestCase {
    name: "ArtistPortrait"
    when: windowShown
    visible: true
    width: 400; height: 400
    Component { id: maker; ArtistPortrait { width:200; height:200 } }
    function test_a_manual_image_takes_precedence_without_a_metadata_job() {
        const portrait = createTemporaryObject(maker, this, {name:"Artist",chosen:"file:///chosen.jpg"})
        const resolver = findChild(portrait, "portraitResolver")
        compare(resolver.active, false)
        compare(portrait.source.toString(), "file:///chosen.jpg")
        resolver.source = "file:///automatic.jpg"
        compare(portrait.source.toString(), "file:///chosen.jpg")
    }
    function test_a_missing_image_can_be_looked_for_and_says_how_it_went() {
        const portrait = createTemporaryObject(maker, this, {name:"Artist"})
        const resolver = findChild(portrait, "portraitResolver")
        compare(portrait.findable, true)
        compare(findChild(portrait, "portraitSearch"), null)
        portrait.look()
        compare(resolver.looks, 1)
        compare(findChild(portrait, "portraitSearch").text, "Looking for an image…")
        compare(portrait.findable, false, "one search at a time")
        resolver.search = "missing"
        compare(findChild(portrait, "portraitSearch").text, "No image found")
        compare(portrait.findable, true)
        findChild(portrait, "portraitSearchEnd").triggered()
        tryVerify(() => findChild(portrait, "portraitSearch") === null)
        portrait.chosen = "file:///chosen.jpg"
        compare(portrait.findable, false, "nothing to look for")
    }
    function test_offscreen_and_recycled_cards_cancel_metadata_and_release_images() {
        const portrait = createTemporaryObject(maker, this, {name:"First artist"})
        const resolver = findChild(portrait, "portraitResolver")
        compare(resolver.active, true)
        resolver.source = "file:///first.jpg"
        compare(portrait.source.toString(), "file:///first.jpg")
        portrait.activeImages = false
        compare(resolver.active, false)
        compare(portrait.source.toString(), "")
        portrait.name = "Second artist"
        compare(resolver.name, "Second artist")
        portrait.activeImages = true
        compare(resolver.active, true)
        compare(portrait.source.toString(), "")
    }
    function test_a_picture_taken_away_is_not_looked_for_until_it_is_let_back() {
        const portrait = createTemporaryObject(maker, this, {name:"Blue Note",label:true,keptOnly:true})
        const resolver = findChild(portrait, "portraitResolver")
        compare([resolver.label, resolver.keptOnly, resolver.active].join(), "true,true,true")
        resolver.source = "file:///found.jpg"
        portrait.removed = true
        compare(resolver.active, false)
        compare(portrait.source.toString(), "")
        portrait.removed = false
        compare(resolver.active, true)
        portrait.look()
        compare(resolver.looks, 1)
    }
}
