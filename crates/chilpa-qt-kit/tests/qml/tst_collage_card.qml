import QtQuick
import QtTest
import QtQuick.Window
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns"

// The card of a mix: Tab reaches it, Enter opens it and Space plays it, and
// what it is called and shown with holds at any width and any scale.
TestCase {
    id: test
    name: "CollageCard"
    when: windowShown && TextAudit.ready
    visible: true
    width: 900
    height: 400

    readonly property string longName: "Everything that sounds like the last hour of a very long drive home"
    readonly property string unbroken: "Donaudampfschifffahrtsgesellschaftskapitänsmützenabzeichen"

    Component {
        id: factory
        Row {
            property alias first: one
            property alias second: two
            x: 20; y: 20
            spacing: CardLayout.cardWidth / 4
            CollageCard { id: one; objectName: "first"; name: "Melancholic"; detail: "165 tracks"; covers: ["/m/a b.jpg", "/m/b.jpg", "/m/c.jpg", "/m/d.jpg"] }
            CollageCard { id: two; objectName: "second"; name: "Party"; detail: "Not enough tracks yet"; canPlay: false }
        }
    }
    SignalSpy { id: opened; signalName: "opened" }
    SignalSpy { id: played; signalName: "played" }

    Item {
        id: around
        property var keys: []
        Keys.onPressed: (event) => keys.push(event.key)
    }
    property var cards: null
    function init() {
        cards = createTemporaryObject(factory, test)
        opened.target = cards.first; played.target = cards.first
        opened.clear(); played.clear()
        mouseMove(test, test.width - 1, test.height - 1)
        test.Window.window.contentItem.forceActiveFocus()
    }
    function ring(card) { return findChild(card, "collageCardRing") }
    function tiles(card) {
        const found = [], walk = item => { if (item.objectName === "artImage" && item.visible !== undefined && item.source.toString() !== "") found.push(item); for (const child of item.children) walk(child) }
        walk(card)
        return found
    }

    function test_tab_reaches_each_card_once_and_shows_where_it_is() {
        verify(!ring(cards.first).visible)
        keyClick(Qt.Key_Tab)
        verify(cards.first.activeFocus, "Tab reaches the card")
        verify(ring(cards.first).visible, "and the ring says so")
        keyClick(Qt.Key_Tab)
        verify(cards.second.activeFocus, "Play is not a stop of its own")
        verify(!ring(cards.first).visible)
    }

    function test_enter_opens_and_space_plays() {
        cards.first.forceActiveFocus()
        keyClick(Qt.Key_Return)
        compare([opened.count, played.count], [1, 0])
        keyClick(Qt.Key_Enter)
        compare([opened.count, played.count], [2, 0])
        keyClick(Qt.Key_Space)
        compare([opened.count, played.count], [2, 1])
    }

    function test_a_card_with_nothing_to_play_still_opens() {
        opened.target = cards.second; played.target = cards.second
        cards.second.forceActiveFocus()
        verify(!findChild(cards.second, "collageCardPlay"), "no Play over it")
        keyClick(Qt.Key_Space)
        keyClick(Qt.Key_Return)
        compare([opened.count, played.count], [1, 0])
    }

    // What is around the card hears a Space the card has no use for: in the
    // window it is Play and Pause.
    function test_space_goes_on_when_there_is_nothing_to_play() {
        around.keys = []
        cards.parent = around
        cards.second.forceActiveFocus()
        keyClick(Qt.Key_Space)
        compare(around.keys, [Qt.Key_Space], "with nothing to play it is not the card's")
        cards.first.forceActiveFocus()
        keyClick(Qt.Key_Space)
        compare(around.keys, [Qt.Key_Space], "and with something it is")
        compare(played.count, 1)
    }

    function test_play_is_a_button_with_a_name_even_at_rest() {
        const play = findChild(cards.first, "collageCardPlayButton")
        verify(play, "there is an object to read")
        verify(play.visible && play.width > 0)
        compare(play.Accessible.role, Accessible.Button)
        compare(play.Accessible.name, I18n.tr("Play", I18n.rev) + ", Melancholic")
        play.Accessible.pressAction()
        compare([opened.count, played.count], [0, 1])
        verify(!findChild(cards.second, "collageCardPlayButton").visible, "nothing to play, nothing to press")
    }

    function test_the_pointer_plays_on_play_and_opens_anywhere_else() {
        const card = cards.first
        verify(!findChild(card, "collageCardPlay"), "nothing covers a card at rest")
        mouseMove(card, card.width / 2, card.width / 2)
        tryVerify(() => findChild(card, "collageCardPlay"))
        const play = findChild(card, "collageCardPlay")
        waitForRendering(play)
        mouseClick(play, play.width / 2, play.height / 2)
        compare([opened.count, played.count], [0, 1], "Play does not open the card too")
        mouseClick(card, card.width / 2, card.width / 4)
        mouseClick(card, card.width / 4, card.height - 4)
        compare([opened.count, played.count], [2, 1])
    }

    function test_it_says_what_it_is() {
        compare(cards.first.Accessible.role, Accessible.Button)
        compare(cards.first.Accessible.name, "Melancholic, 165 tracks")
        cards.first.detail = ""
        compare(cards.first.Accessible.name, "Melancholic")
    }

    function test_a_mosaic_a_single_cover_or_a_glyph() {
        const card = cards.first
        compare(tiles(card).length, 4)
        card.covers = ["/m/a.jpg", "/m/b.jpg"]
        compare(tiles(card).length, 1, "fewer than four are one whole cover")
        compare(tiles(card)[0].width, card.width)
        verify(!findChild(card, "collageCardEmpty").visible)
        card.covers = []
        compare(tiles(card).length, 0)
        verify(findChild(card, "collageCardEmpty").visible)
    }

    // Asked in the pixels of the screen: at scale 2, twice what is drawn.
    // Run it with QT_SCALE_FACTOR=2 too.
    function test_covers_are_asked_at_the_size_of_the_screens_pixels() {
        const card = cards.first, scale = Screen.devicePixelRatio
        const wanted = size => Math.ceil(size * scale / Metrics.artDecodeStep) * Metrics.artDecodeStep
        for (const tile of tiles(card)) {
            compare(tile.sourceSize.width, wanted(tile.width))
            verify(tile.sourceSize.width >= tile.width * scale)
            verify(tile.source.toString().startsWith("image://cover/" + wanted(tile.width) + "/"), tile.source)
            compare(tile.width * scale, Math.round(tile.width * scale), "a tile ends on a pixel")
        }
        card.covers = ["/m/a.jpg"]
        compare(tiles(card)[0].sourceSize.width, wanted(card.width))
    }

    function test_its_words_stay_inside_data() {
        return [
            { tag: "usual", width: CardLayout.cardWidth, name: "Melancholic" },
            { tag: "long", width: CardLayout.cardWidth, name: longName },
            { tag: "unbroken", width: CardLayout.cardWidth, name: unbroken },
            { tag: "narrow", width: CardLayout.cardWidth / 2, name: longName },
            { tag: "narrow unbroken", width: CardLayout.cardWidth / 2, name: unbroken }
        ]
    }
    function test_its_words_stay_inside(data) {
        const card = cards.first
        card.width = data.width
        card.name = data.name
        card.detail = "Based on what you played, " + data.name
        waitForRendering(card)
        const name = findChild(card, "collageCardName"), detail = findChild(card, "collageCardDetail"), cover = findChild(card, "collageCardCover")
        compare([cover.width, cover.height], [data.width, data.width], "the cover stays square")
        for (const text of [name, detail]) {
            compare(text.lineCount, 1)
            verify(text.width <= card.width && text.contentWidth <= text.width + 1, text.objectName + ": " + text.contentWidth + " in " + text.width)
        }
        compare(name.truncated, data.tag !== "usual")
        const top = name.mapToItem(card, 0, 0).y, bottom = detail.mapToItem(card, 0, detail.height).y
        verify(top >= cover.height && bottom <= card.height, "between the cover and the card's end: " + bottom + " of " + card.height)
        compare(card.height, data.width + Metrics.cardTextGap + Metrics.cardTextHeight)
        // Play fits on the narrowest cover.
        card.forceActiveFocus()
        const play = findChild(card, "collageCardPlay"), at = play.mapToItem(cover, 0, 0)
        verify(at.x >= 0 && at.y >= 0 && at.x + play.width <= cover.width && at.y + play.height <= cover.height)
    }
}
