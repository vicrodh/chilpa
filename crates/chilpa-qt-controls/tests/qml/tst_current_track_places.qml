import QtQuick
import QtTest
import app.chilpa
import app.chilpa.controls
import app.chilpa.sources
import "../../qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

TestCase {
    name: "CurrentTrackPlaces"

    WindowActions { id: actions; controls: null; commandBar: null; sheet: null; settings: null }

    function init() {
        Navigation.went = []
        Navigation.page = ""
        Navigation.selectedId = 0
        Sources.state = ({})
        Sources.creditDocuments = ({})
        Sources.asked = []
        Player.path = "/test.wav"
        Player.artist = "Fixture artist"
        Player.albumId = 0
        Player.origin = ""
    }
    function cleanup() { init() }

    function both(shortcut, argument, check) {
        actions.run(shortcut)
        check()
        Navigation.went = []
        Navigation.page = ""
        Sources.asked = []
        actions.run("nav.go", { argument: argument })
        check()
    }

    function test_the_source_opens_where_playback_started() {
        Player.origin = "fixture-origin"
        Navigation.visit = 7
        both("nav.current.source", "source", () => {
            compare(Navigation.went, ["origin", "fixture-origin"])
            compare(Visit.sought, 7, "its list is asked for the playing track")
            Visit.sought = -1
        })
        Navigation.visit = 0
    }

    function test_without_an_origin_the_source_opens_nothing() {
        both("nav.current.source", "source", () => compare(Navigation.went, []))
    }

    function test_the_album_opens_its_page() {
        Player.albumId = 7
        both("nav.current.album", "album", () => compare([Navigation.page, Navigation.selectedId], ["album", 7]))
    }

    function test_without_an_album_nothing_opens() {
        both("nav.current.album", "album", () => compare([Navigation.page, Navigation.went], ["", []]))
    }

    function test_an_episode_opens_its_parent_data() {
        return [{tag: "album", album: 0}, {tag: "album", album: -7}, {tag: "artist", album: 0}]
    }
    function test_an_episode_opens_its_parent(row) {
        Player.albumId = row.album
        Sources.state = ({ playing_parent: "fixture-media", onAir: "fixture-media episode" })
        both("nav.current." + row.tag, row.tag, () => {
            compare(Navigation.went, ["source", "fixture-media"])
            compare(Navigation.page, "")
            compare(Sources.asked, [["playing_parent", "", ""]])
        })
    }

    function test_a_source_track_opens_its_first_artist_in_the_source() {
        Sources.state = ({ onAir: "fixture track" })
        Sources.creditDocuments = ({ "/test.wav": { links: [
            { name: "Lead", target: "source", key: "fixture native:artist:7" },
            { name: "Guest", target: "source", key: "fixture native:artist:8" }] } })
        both("nav.current.artist", "artist", () => compare(Navigation.went, ["source", "fixture native:artist:7"]))
    }

    function test_a_local_track_opens_the_library_artist() {
        both("nav.current.artist", "artist", () => compare(Navigation.went, ["credit", "Fixture artist", 0]))
    }

    function test_an_entry_on_air_opens_its_page() {
        Sources.state = ({ onAir: "fixture entry" })
        both("nav.current.artist", "artist", () => compare(Navigation.went, ["sourceEntry", "fixture entry"]))
    }
}
