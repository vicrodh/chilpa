import QtQuick
import QtTest
import app.chilpa
import app.chilpa.server.playback
import "qrc:/qt/qml/app/chilpa/server/playback/qml/Components"

// #51: what one server is told. Each switch is kept at once and read back
// from the facade; a server whose reports count the play has no count apart.
TestCase {
    id: test
    name: "ServerPlayback"
    when: windowShown
    visible: true
    width: 960
    height: 700
    ServerPlaybackDialog { id: dialog }
    function init() {
        ServerPlayback.calls = []
        ServerPlayback.state = { name: "Navidrome lab", kind: "subsonic", reports: true, counts_apart: true, report: true, count: true, mark: 50 }
    }
    function cleanup() { dialog.close(); tryCompare(dialog, "visible", false) }
    function field(name) { return findChild(dialog.contentItem, name) }

    function test_each_switch_is_its_own_and_kept_at_once() {
        dialog.show(3)
        tryCompare(dialog, "opened", true)
        compare(field("serverPlaybackName").text, "Navidrome lab")
        const report = field("serverReportPlayback")
        const count = field("serverCountPlays")
        verify(report.checked && count.checked && count.visible)
        report.toggled(false)
        compare(ServerPlayback.calls, [[3, "reportPlayback", "false"]])
        verify(!report.checked, "read back from the facade")
        verify(count.checked, "the count is its own switch")
        const mark = field("serverPlayMark")
        verify(mark.visible)
        mark.released(3)
        compare(ServerPlayback.calls[1], [3, "playMark", "10"], "a play counts from a tenth of the track")
        compare(field("serverPlayMarkValue").text, "10%")
        count.toggled(false)
        verify(!mark.visible, "no mark without a count")
    }

    function test_a_server_whose_reports_count_has_no_count_apart() {
        ServerPlayback.state = { name: "Jellyfin lab", kind: "jellyfin", reports: true, counts_apart: false, report: true, count: true, mark: 50 }
        dialog.show(4)
        tryCompare(dialog, "opened", true)
        verify(!field("serverCountPlays").parent.visible, "its reports count the play")
        verify(!field("serverPlayMark").visible)
        verify(field("serverReportPlayback").checked)
    }

    function test_lossless_files_come_converted_away_from_home_or_always_at_a_bitrate() {
        ServerPlayback.state = { name: "Navidrome lab", kind: "subsonic", reports: true, counts_apart: true, report: true, count: true, mark: 50,
            converts: true, convert: "never", bitrate: 192, bitrates: [96, 128, 192, 256, 320], away: false }
        dialog.show(3)
        tryCompare(dialog, "opened", true)
        const convert = field("serverConvert")
        verify(convert.visible)
        compare(convert.current, 0)
        verify(convert.options[1].disabled, "away from home needs an address away from home")
        verify(field("serverConvertAway").visible)
        verify(!field("serverBitrate").parent.visible, "no bitrate while nothing is converted")
        convert.activated(2)
        compare(ServerPlayback.calls, [[3, "convert", "always"]])
        compare(convert.current, 2, "read back from the facade")
        const bitrate = field("serverBitrate")
        verify(bitrate.parent.visible)
        compare(bitrate.current, 2)
        compare(bitrate.options[2].text, "192 kbps")
        bitrate.activated(1)
        compare(ServerPlayback.calls[1], [3, "bitrate", "128"])
        compare(bitrate.current, 1)
    }

    function test_a_server_that_does_not_convert_does_not_offer_it() {
        ServerPlayback.state = { name: "Plex lab", kind: "plex", reports: true, counts_apart: true, report: true, count: true, mark: 50, converts: false }
        dialog.show(5)
        tryCompare(dialog, "opened", true)
        verify(!field("serverConvert").parent.visible)
        ServerPlayback.state = Object.assign({}, ServerPlayback.state, {kind: "subsonic", converts: true, convert: "away", bitrate: 256, bitrates: [96, 128, 192, 256, 320], away: true})
        dialog.reload()
        verify(field("serverConvert").parent.visible)
        compare(field("serverConvert").current, 1)
        verify(!field("serverConvertAway").visible)
    }
}
