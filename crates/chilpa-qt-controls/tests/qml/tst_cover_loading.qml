import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Components"

// The veil over the player's cover while a track asked for is on its way.
TestCase {
    name: "CoverLoading"
    when: windowShown
    visible: true
    width: 200
    height: 100

    Rectangle {
        id: cover
        width: Metrics.lcdArt
        height: Metrics.lcdArt
        radius: Metrics.radiusArtSmall
        CoverLoading { id: veil; anchors.fill: parent; radius: cover.radius }
    }

    function cleanup() {
        Player.loading = false
        Player.path = "/test.wav"
    }

    function spinner() {
        return veil.children[0]
    }

    function test_it_shows_only_while_a_shown_track_loads() {
        verify(!veil.visible)
        Player.loading = true
        verify(veil.visible)
        Player.path = ""
        verify(!veil.visible, "no cover to veil before the first track")
    }

    function test_it_covers_the_cover_with_the_spinner_at_half() {
        Player.loading = true
        compare(veil.width, cover.width)
        compare(veil.height, cover.height)
        compare(veil.radius, cover.radius)
        compare(spinner().size, Math.round(cover.width / 2))
        compare(spinner().glyph, Icons.loader2)
        verify(Qt.colorEqual(veil.color, Theme.color.artScrim))
    }

    function test_the_spinner_holds_the_clock_only_while_shown() {
        compare(Pulse.held, 0)
        Player.loading = true
        compare(Pulse.held, 1)
        Player.loading = false
        compare(Pulse.held, 0)
    }
}
