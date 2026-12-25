import QtQuick
import QtTest
import app.chilpa
import app.chilpa.controls
import app.chilpa.sources
import "../../qml/Components"

TestCase {
    name: "CurrentArtist"

    WindowActions { id: actions; controls: null; commandBar: null; sheet: null; settings: null }

    function init() {
        Navigation.went = []
        Sources.state = ({})
        Sources.trackArtists = ({})
        Sources.asked = []
        Player.path = "/test.wav"
        Player.artist = "Fixture artist"
    }

    function test_the_source_shortcut_asks_for_the_playing_track() {
        Player.origin = "fixture-origin"
        actions.run("nav.current.source")
        compare(Navigation.went, ["origin", "fixture-origin"])
        compare(Navigation.revealPath, "/test.wav")
        Navigation.visit += 1
        compare(Navigation.revealPath, "")
        Navigation.went = []
        Player.origin = ""
        actions.run("nav.current.source")
        compare(Navigation.went, [])
    }

    function test_go_source_does_what_the_shortcut_does() {
        Player.origin = "fixture-origin"
        actions.run("nav.go", { argument: "source" })
        compare(Navigation.went, ["origin", "fixture-origin"])
        compare(Navigation.revealPath, "/test.wav")
    }

    function test_a_request_no_list_takes_expires() {
        Player.origin = "fixture-origin"
        actions.run("nav.current.source")
        compare(Navigation.revealPath, "/test.wav")
        tryCompare(Navigation, "revealPath", "", 6000)
    }

    function test_a_source_track_opens_its_source_artist() {
        Sources.trackArtists = ({ "/test.wav": "fixture native:artist:7" })
        actions.run("nav.current.artist")
        compare(Navigation.went, ["source", "fixture native:artist:7"])
        Navigation.went = []
        actions.run("nav.go", { argument: "artist" })
        compare(Navigation.went, ["source", "fixture native:artist:7"])
    }

    function test_a_local_track_opens_the_library_artist() {
        actions.run("nav.current.artist")
        compare(Navigation.went, ["credit", "Fixture artist", 0])
    }

    function test_an_entry_on_air_opens_its_page() {
        Sources.state = ({ onAir: "fixture entry" })
        actions.run("nav.current.artist")
        compare(Navigation.went, ["sourceEntry", "fixture entry"])
    }

    function test_a_station_opens_its_parent() {
        Sources.state = ({ playing_parent: "fixture station" })
        actions.run("nav.current.artist")
        compare(Navigation.went, ["source", "fixture station"])
        compare(Sources.asked, [["playing_parent", "", ""]])
    }
}
