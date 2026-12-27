import QtQuick
import QtQuick.Window
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.immersive
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Components"
import "../../qml/Patterns"
import "../../qml/Screens"
import "../../qml/Theme"

// The immersive view: it shows and takes the keys when the bridge opens,
// Escape leaves it, the chrome hides after a rest and wakes on a move,
// the bar plays and seeks, the view menu walks the panels, the settle
// eases on the pulse and nothing moves while closed.
TestCase {
    id: test
    name: "Immersive"
    when: windowShown
    visible: true
    width: 900
    height: 600

    QtObject {
        id: controls
        property bool immersiveOpen: false
        property int asked: 0
        signal immersiveAsked()
        function pressed(event) {}
    }
    ImmersiveView {
        id: view
        anchors.fill: parent
        window: test.Window.window
        controls: controls
    }

    function init() {
        Immersive.open = false
        Immersive.viewMode = 1
        Immersive.mode = 0
        Immersive.splitPanel = 0
        Immersive.scene = 0
        Immersive.views = []
        Player.path = "/test.wav"
        Player.art = ""
        Player.playing = true
        Player.paused = false
        Player.toggles = 0
        Player.sought = -1
        Player.position = 9
        Player.duration = 30
        SettingsModel.lyricsTranslation = false
        Immersive.open = true
        waitForRendering(view)
    }

    function cleanup() { shown.visibility = Window.Windowed; view.window = test.Window.window; Player.albumId = 42; SettingsModel.preferences = ({}); Prefs.rev++ }

    function test_opening_shows_the_view_and_tells_the_controls() {
        verify(view.visible)
        compare(controls.immersiveOpen, true)
        Immersive.open = false
        verify(!view.visible)
        compare(controls.immersiveOpen, false)
    }

    function test_closing_releases_content_and_reopening_keeps_the_selected_view() {
        Immersive.viewMode = 0
        Immersive.mode = 1
        Immersive.open = false
        compare(view.content, null, "I release the whole visual tree")
        tryVerify(() => findChild(view, "immersiveBar") === null)
        Player.art = "qrc:/qt/qml/app/chilpa/kit/assets/logo.png"
        compare(view.content, null, "a cover change cannot recreate hidden content")
        Immersive.open = true
        verify(view.content !== null)
        compare(Immersive.viewMode, 0)
        compare(Immersive.mode, 1, "I reopen the selected panel")
    }

    // A record may have a video and no still cover at all.
    function test_a_video_without_a_still_cover_plays_in_both_views_data() {
        return [{ tag: "split", viewMode: 1, mode: 0 }, { tag: "static", viewMode: 0, mode: 1 }]
    }
    function test_a_video_without_a_still_cover_plays_in_both_views(data) {
        Immersive.viewMode = data.viewMode
        Immersive.mode = data.mode
        SettingsModel.preferences = {"appearance.movingCoversImmersive": "true"}
        Prefs.rev++
        Player.albumId = 7
        tryVerify(() => findChild(view, "filmCover") !== null)
        const film = findChild(view, "filmCover")
        tryVerify(() => film.wanted)
        verify(film.width > 0 && film.width === film.height)
    }

    QtObject { id: shown; property int visibility: Window.Windowed; readonly property Item contentItem: test }
    // Wayland says minimized and takes it back at once: the panels, and the
    // video in them, are not to be built again for that.
    function test_a_window_minimized_for_an_instant_keeps_its_panels() {
        view.window = shown
        const film = findChild(view, "filmCover")
        verify(film !== null)
        shown.visibility = Window.Minimized
        wait(1) // Its own turn of the loop, as when no click asked for it.
        shown.visibility = Window.Windowed
        wait(150)
        verify(findChild(view, "filmCover") === film, "the same panel stays")
        shown.visibility = Window.Minimized
        tryVerify(() => findChild(view, "filmCover") === null)
        shown.visibility = Window.Windowed
        tryVerify(() => findChild(view, "filmCover") !== null)
    }

    function test_escape_leaves_the_view() {
        view.forceActiveFocus()
        keyClick(Qt.Key_Escape)
        compare(Immersive.open, false)
    }

    function test_the_chrome_hides_after_a_rest_and_wakes_on_a_move() {
        verify(view.content.chromeVisible)
        view.content.chromeVisible = false
        mouseMove(view, 300, 300)
        mouseMove(view, 320, 310)
        verify(view.content.chromeVisible, "a real move wakes it")
    }

    function test_the_bar_plays_and_seeks() {
        const play = findChild(view, "immersivePlay")
        verify(play !== null)
        mouseClick(play, play.width / 2, play.height / 2)
        compare(Player.toggles, 1)
        const bar = findChild(view, "immersiveBar")
        verify(bar !== null)
        mouseClick(bar, bar.width / 2, Stage.tinyTop + Stage.tinyGrab / 2)
        verify(Player.sought >= 0, "the thin bar seeks")
        verify(Math.abs(Player.sought - 15) < 2, "to the middle: " + Player.sought)
    }

    function test_the_bars_menu_leaves_the_view_and_dies_with_it() {
        const more = findChild(view, "immersiveMore")
        verify(more !== null)
        mouseClick(more, more.width / 2, more.height / 2)
        const menu = findChild(view, "immersiveExitMenu")
        verify(menu !== null)
        tryVerify(() => menu.opened, 1000, "the menu opens")
        const row = findChild(view, "immersiveExitRow")
        verify(row !== null)
        verify(row.height > 0, "the row has a height to click: " + row.height)
        mouseClick(row, row.width / 2, row.height / 2)
        compare(Immersive.open, false, "Exit Immersive leaves")
        tryVerify(() => findChild(view, "immersiveExitMenu") === null, 1000, "the menu goes with the view")
        Immersive.open = true
        waitForRendering(view)
        const reopenedMore = findChild(view, "immersiveMore")
        const reopenedMenu = findChild(view, "immersiveExitMenu")
        mouseClick(reopenedMore, reopenedMore.width / 2, reopenedMore.height / 2)
        tryVerify(() => reopenedMenu.opened, 1000)
        Immersive.open = false
        tryVerify(() => findChild(view, "immersiveExitMenu") === null, 1000, "an Escape-style exit releases it too")
    }

    function test_the_corner_button_leaves_the_view_beside_the_bar() {
        const leave = findChild(view, "immersiveLeave")
        const bar = findChild(view, "immersiveBar")
        verify(leave !== null)
        compare(leave.x, Stage.edge, "at the left edge")
        const middle = leave.mapToItem(view, 0, leave.height / 2).y
        const barMiddle = bar.mapToItem(view, 0, bar.height / 2).y
        verify(Math.abs(middle - barMiddle) <= 1, "level with the bar: " + middle + " against " + barMiddle)
        view.content.chromeVisible = false
        verify(!leave.enabled, "it hides with the chrome")
        view.content.chromeVisible = true
        mouseClick(leave, leave.width / 2, leave.height / 2)
        compare(Immersive.open, false, "it leaves the view")
    }

    function test_spectrum_cycles_in_place_and_remembers_its_variant() {
        SettingsModel.keep("ui.immersive.spectrum.variant", "0")
        Visualizer.bars = Array(16).fill(0.9)
        Immersive.setView(0, 3, 0)
        waitForRendering(view)
        const button = findChild(view, "immersiveSpectrumCycle")
        const leave = findChild(view, "immersiveLeave")
        compare(findChild(view, "immersiveSpectrumVisualizer"), null)
        verify(button !== null && button.visible)
        compare(button.x, leave.x + leave.width + Metrics.gap16)
        compare(button.y, leave.y)
        for (const mode of [5, 6, 0, 5]) {
            mouseClick(button, button.width / 2, button.height / 2)
            const renderer = findChild(view, "immersiveSpectrumVisualizer")
            if (mode === 0) tryVerify(() => findChild(view, "immersiveSpectrumVisualizer") === null)
            else {
                compare(renderer.mode, mode)
                for (let tick = 0; tick < 20; ++tick) Pulse.ms += Pulse.period
                verify(findChild(view, "immersiveSpectrumState").values[0] > 0.8)
                waitForRendering(view)
                const picture = grabImage(view)
                verify(picture.red(15, 400) + picture.green(15, 400) + picture.blue(15, 400) > 30,
                    "the variant paints its current bars through the selected backend")
            }
            compare(SettingsModel.kept("ui.immersive.spectrum.variant"), String(mode))
        }
        Immersive.open = false
        tryVerify(() => findChild(view, "immersiveSpectrumVisualizer") === null)
        Immersive.open = true
        waitForRendering(view)
        compare(findChild(view, "immersiveSpectrumVisualizer").mode, 5)
        Immersive.setView(0, 0, 0)
        verify(!findChild(view, "immersiveSpectrumCycle").visible)
        tryVerify(() => findChild(view, "immersiveSpectrumVisualizer") === null)
    }

    function test_the_header_walks_the_views() {
        const header = findChild(view, "immersiveHeader")
        verify(header !== null)
        header.cycle(1)
        compare(Immersive.views.length, 1)
        compare(Immersive.views[0][0], 1, "from split lyrics, next is the next split panel")
        compare(Immersive.views[0][2], 3)
    }

    function test_the_settle_eases_toward_the_frame_on_the_pulse() {
        const settle = settleMaker.createObject(test)
        settle.target = [1, 0.5]
        Pulse.ms += Pulse.period
        verify(settle.at(0) > 0.4 && settle.at(0) < 0.5, "a step of easeK: " + settle.at(0))
        Pulse.ms += Pulse.period
        verify(settle.at(0) > 0.6, "and closer on the next: " + settle.at(0))
        settle.live = false
        settle.target = [0, 0]
        Pulse.ms += Pulse.period
        verify(settle.at(0) > 0.6, "frozen, it holds")
        settle.destroy()
    }
    Component { id: settleMaker; StreamSettle {} }

    readonly property string translated: JSON.stringify({ status: "found", source: "Somewhere", translation: 0, document: { schema: 1, timing: "line", lines: [
        { start_ms: 1000, text: "One two three" }, { start_ms: 5000, text: "Four" } ], layers: [
        { kind: "translation", language: "es", lines: [{ line: 0, text: "Uno dos tres" }, { line: 1, text: "Cuatro" }] } ] } })

    function test_the_lyrics_offer_their_translation_where_they_show() {
        Player.lyricsJson = translated
        Player.lyricsSynced = true
        Player.lyricsLine = 1
        Immersive.setView(1, 0, 0)
        waitForRendering(view)
        const split = findChild(view, "immersiveSplitTranslate")
        verify(split !== null && split.visible, "the split's lyrics offer it at their bottom right")
        compare(findChild(view, "immersiveSplitLyrics").translation, null, "and wait to be asked")
        mouseClick(split)
        compare(findChild(view, "immersiveSplitLyrics").translation[1], "Cuatro")
        Immersive.setView(1, 0, 5)
        waitForRendering(view)
        const card = findChild(view, "immersiveCardTranslate")
        verify(card !== null && card.visible && card.on, "the card's line keeps the same choice")
        mouseClick(card)
        verify(!card.on)
        Player.lyricsJson = JSON.stringify({ status: "searching" })
        verify(!card.visible, "lyrics without a translation offer none")
    }

    function test_the_lyrics_translation_persists_across_tracks_and_reopen() {
        const plain = JSON.stringify({ status: "found", source: "File", translation: null, document: { schema: 1, timing: "line", lines: [
            { start_ms: 1000, text: "One two three" }, { start_ms: 5000, text: "Four" } ] } })
        Player.lyricsJson = translated
        Player.lyricsSynced = true
        Player.lyricsLine = 1
        Immersive.setView(1, 0, 0)
        waitForRendering(view)
        const split = findChild(view, "immersiveSplitTranslate")
        verify(split !== null && split.visible)
        mouseClick(split)
        compare(findChild(view, "immersiveSplitLyrics").translation[1], "Cuatro")
        verify(SettingsModel.lyricsTranslation)
        Player.lyricsJson = JSON.stringify({ status: "searching" })
        Player.lyricsJson = plain
        Immersive.setView(1, 0, 5)
        waitForRendering(view)
        const card = findChild(view, "immersiveCardTranslate")
        verify(card !== null && !card.visible)
        verify(SettingsModel.lyricsTranslation)
        Player.lyricsJson = translated
        verify(card.visible && card.on)
        Immersive.open = false
        Immersive.open = true
        Immersive.setView(1, 0, 0)
        waitForRendering(view)
        const reopened = findChild(view, "immersiveSplitTranslate")
        verify(reopened !== null && reopened.visible && reopened.on)
        compare(findChild(view, "immersiveSplitLyrics").translation[1], "Cuatro")
        mouseClick(reopened)
        verify(!SettingsModel.lyricsTranslation)
        Player.lyricsJson = JSON.stringify({ status: "searching" })
        Player.lyricsJson = translated
        verify(!reopened.on)
    }

    function test_the_view_picker_moves_right_only_on_a_mac() {
        const header = findChild(view, "immersiveHeader")
        const trigger = findChild(header, "immersiveViewTrigger")
        header.pickerTrailing = false
        compare(trigger.x, 0)
        header.pickerTrailing = true
        // The capsule's open width is kept free, so the picker never slides.
        verify(trigger.x + trigger.width < header.width - 40 - 36 * 2, "clear of the capsule however wide it opens")
        compare(trigger.x, header.width - findChild(header, "immersiveViewTrigger").parent.children.find(c => c.openWide !== undefined).openWide - 12 - trigger.width)
        header.pickerTrailing = Qt.platform.os === "osx"
    }

    function test_the_view_menu_opens_inside_the_window_from_the_right_end() {
        const header = findChild(view, "immersiveHeader")
        const trigger = findChild(header, "immersiveViewTrigger")
        const menu = findChild(header, "immersiveViewMenu")
        header.pickerTrailing = true
        waitForRendering(view)
        menu.openBelow(trigger)
        tryCompare(menu, "opened", true)
        const left = header.mapToItem(null, menu.x, 0).x
        verify(left >= 0, "not cut at the left: " + left)
        verify(left + menu.width <= test.Window.window.width, "not cut at the right: " + (left + menu.width) + " of " + test.Window.window.width)
        menu.close()
        header.pickerTrailing = Qt.platform.os === "osx"
    }

    function test_the_focus_lyrics_say_when_there_are_none() {
        Player.lyricsJson = ""
        Immersive.setView(0, 4, 0)
        waitForRendering(view)
        const empty = findChild(view, "immersiveNoLyrics")
        verify(empty !== null && empty.visible)
    }
}
