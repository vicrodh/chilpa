import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.player
import "qrc:/qt/qml/app/chilpa/controls/qml/Components"
import "../../qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// The heart in the player's bar: it is about what plays now, it waits for a
// source, and it keeps its place when there is nothing to mark.
TestCase {
    name: "PlayingHeart"
    when: windowShown
    visible: true
    width: 200; height: 100

    PlayingHeart { id: heart }
    WindowRequests {}

    function init() {
        Ratings.favorites = {}
        Ratings.sources = ({})
        Ratings.pendingTracks = ({})
        PlayingMark.next = "0"
        PlayingMark.key = "7"
        ++Ratings.rev
    }
    function test_a_click_marks_and_unmarks_what_plays() {
        verify(heart.enabled && !heart.checked)
        mouseClick(heart)
        verify(Ratings.favorites["track:7"])
        verify(heart.checked)
        compare(heart.glyph, Icons.heartFilled)
        mouseClick(heart)
        verify(!Ratings.favorites["track:7"])
        verify(!heart.checked)
    }
    function test_a_mark_made_elsewhere_shows_here() {
        Ratings.setFavorite("track", "7", true)
        verify(heart.checked)
    }
    function test_the_next_track_is_asked_once() {
        PlayingMark.next = "9"
        const asked = PlayingMark.asked
        Player.path = "/other.wav"
        compare(PlayingMark.key, "9")
        ++Ratings.rev
        compare(PlayingMark.asked, asked + 1, "a known track is not looked for again")
        Player.path = "/test.wav"
    }
    function test_a_track_no_list_knew_is_looked_for_when_the_marks_change() {
        PlayingMark.key = "0"
        verify(!heart.enabled)
        verify(heart.visible, "the bar does not move from track to track")
        PlayingMark.next = "-4"
        Ratings.sources = ({ "-4": true })
        ++Ratings.rev
        compare(PlayingMark.key, "-4")
        verify(heart.enabled)
    }
    function test_it_turns_until_the_source_answers() {
        PlayingMark.key = "-4"
        Ratings.sources = ({ "-4": true })
        Ratings.pendingTracks = ({ "-4": true })
        ++Ratings.rev
        verify(heart.busy)
        tryVerify(() => heart.progressMark !== null)
        mouseClick(heart)
        verify(!Ratings.favorites["track:-4"])
        Ratings.pendingTracks = ({})
        ++Ratings.rev
        verify(!heart.busy)
    }
}
