import QtQuick
import QtTest
import app.chilpa.playlists
import app.chilpa
import app.chilpa.devices
import app.chilpa.kit
import app.chilpa.controls
import app.chilpa.mixtapes
import app.chilpa.tags
import "../../../chilpa-qt-kit/qml/Theme"
import "../../qml/Components"

TestCase {
    name: "TrackMenuActions"
    when: windowShown
    visible: true
    width: 960
    height: 600
    TrackListModel { id: tracks }
    TrackMenu { id: menu; model: tracks }

    function entry(action) {
        for (const item of menu.entryItems)
            if (item.entry !== undefined && item.entry.act === action) return item
        return null
    }
    function cleanup() { menu.close(); Prefs.collectionsOn = false; Tags.submenu = "[]" }

    function test_play_later_click_dispatches_the_target_row_and_closes() {
        menu.show(3, 100, 100)
        tryCompare(menu, "opened", true)
        const later = entry("later")
        verify(later !== null)
        waitForRendering(later)
        mouseClick(later, later.width / 2, later.height / 2)
        compare(tracks.lastAction, "later")
        compare(tracks.lastRow, 3)
        tryCompare(menu, "visible", false)
    }

    function test_playlist_action_is_a_dialog_not_a_submenu() {
        menu.show(2, 100, 100)
        tryCompare(menu, "opened", true)
        const pick = entry("pick")
        verify(pick !== null)
        verify(!pick.entry.submenu)
        waitForRendering(pick)
        mouseClick(pick, pick.width / 2, pick.height / 2)
        tryCompare(menu, "visible", false)
        compare(AddToPlaylist.lastAsked, "[42,43]", "the window's one picker is asked for the tracks")
    }
    SignalSpy { id: infoAsked; target: NowAbout; signalName: "trackInfoRequested" }
    function test_track_info_asks_for_the_chosen_row_and_plays_nothing() {
        tracks.lastAction = ""
        Player.path = "/music/Playing.flac"
        menu.show(3, 100, 100)
        tryCompare(menu, "opened", true)
        const info = entry("info")
        verify(info !== null)
        compare(info.entry.glyph, Icons.infoCircle)
        waitForRendering(info)
        mouseClick(info, info.width / 2, info.height / 2)
        compare(infoAsked.count, 1)
        compare([infoAsked.signalArguments[0][0], infoAsked.signalArguments[0][1]], ["/music/Track 3.flac", "Track 3"])
        compare(tracks.lastAction, "", "the track was not played or queued")
        compare(Player.path, "/music/Playing.flac")
        tryCompare(menu, "visible", false)
    }
    function test_device_action_keeps_the_complete_selection_and_opens_its_review() {
        menu.show(2,100,100)
        tryCompare(menu,"opened",true)
        const sync = entry("sync")
        verify(sync !== null)
        waitForRendering(sync)
        mouseClick(sync,sync.width / 2,sync.height / 2)
        compare(DeviceSync.lastAction,["tracks","[42,43]"])
        compare(Navigation.page,"deviceSync")
        tryCompare(menu,"visible",false)
    }

    function test_the_tracks_go_to_a_collection_only_while_there_are_collections() {
        const acts = () => menu.entries.map(entry => entry.act || "")
        Tags.submenu = '[{"text":"Tags","act":"tags:"}]'
        menu.show(2, 100, 100)
        const off = acts()
        verify(off.includes("pick") && !off.includes("collect"))
        menu.close()
        Mixtapes.reset()
        Prefs.collectionsOn = true
        menu.show(2, 100, 100)
        tryCompare(menu, "opened", true)
        const collect = entry("collect"), at = acts().indexOf("collect")
        compare([collect.entry.text, collect.entry.glyph], ["Add to collection…", Icons.stack2])
        compare(acts()[at - 1], "pick")
        compare(acts().filter(act => act !== "collect"), off, "nothing else moved")
        compare(Mixtapes.noted, [], "no track is read to draw the menu")
        waitForRendering(collect)
        mouseClick(collect, collect.width / 2, collect.height / 2)
        compare(Mixtapes.noted, ["ask:tracks:[42,43]"])
        tryCompare(menu, "visible", false)
        // Rows with no playlist to go to have no collection either.
        tracks.unpickable = true
        menu.show(2, 100, 100)
        verify(!acts().includes("collect"))
        tracks.unpickable = false
    }
}
