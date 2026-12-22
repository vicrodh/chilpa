import QtQuick
import QtTest
import app.chilpa.kit
import app.chilpa
import app.chilpa.player
import "../../qml/Patterns"

TestCase {
    name: "ImmersiveFavoriteFeedback"
    when: windowShown
    visible: true
    width: 900; height: 200
    ImmersivePlayerBar { id: bar; shaders: false }
    function init() { PlayingMark.key = "-3"; Ratings.sources = ({ "-3": true }); Ratings.pendingTracks = ({ "-3": true }); ++Ratings.rev }
    function cleanup() { Ratings.pendingTracks = ({}); Ratings.sources = ({}); PlayingMark.key = "0"; ++Ratings.rev; bar.opacity = 1 }
    function test_the_same_pending_bar_stops_when_faded_and_resumes_when_shown() {
        compare(Pulse.held, 1)
        bar.opacity = 0
        compare(Pulse.held, 0)
        bar.opacity = 1
        compare(Pulse.held, 1)
    }
}
