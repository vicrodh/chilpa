import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Components"

// The player's Play while a track asked for is on its way: a breathing ring
// stands in for the glyph, the click still pauses and plays, and the shared
// clock is held only while the ring shows and moves.
TestCase {
    name: "PlayButton"
    when: windowShown
    visible: true
    width: 200
    height: 100

    PlayButton { id: play }

    function ring() {
        return findChild(play, "loadingRing")
    }

    function glyph() {
        return play.children[1]
    }

    function cleanup() {
        Player.loading = false
        Player.playing = true
        Player.paused = false
        play.visible = true
        Motion.reduced = false
    }

    function test_the_ring_stands_in_for_the_glyph_while_loading() {
        verify(!ring().visible, "no ring with nothing on its way")
        tryCompare(glyph(), "text", Icons.playerPauseFilled)
        Player.loading = true
        verify(ring().visible)
        tryCompare(glyph(), "text", "", 1000, "no glyph for audio that has not come")
        compare(ring().width, play.size - Metrics.loadingRingInset)
        compare(ring().border.width, Metrics.loadingRingStroke)
        Player.loading = false
        verify(!ring().visible)
        tryCompare(glyph(), "text", Icons.playerPauseFilled)
    }

    function test_a_click_while_loading_still_toggles() {
        Player.loading = true
        const before = Player.toggles
        mouseClick(play)
        compare(Player.toggles, before + 1)
    }

    function test_the_ring_breathes_on_the_clock_and_lets_it_go() {
        compare(Pulse.held, 0)
        Player.loading = true
        compare(Pulse.held, 1)
        const before = ring().opacity
        tryVerify(() => ring().opacity !== before)
        verify(ring().opacity >= 0.35 && ring().opacity <= 0.8)
        Player.loading = false
        compare(Pulse.held, 0)
    }

    function test_hidden_or_reduced_holds_no_clock() {
        Player.loading = true
        compare(Pulse.held, 1)
        play.visible = false
        compare(Pulse.held, 0)
        play.visible = true
        compare(Pulse.held, 1)
        Motion.reduced = true
        compare(Pulse.held, 0)
        verify(ring().visible, "reduced motion keeps a still ring")
        verify(ring().opacity > 0)
    }
}
