import QtQuick
import "qrc:/qt/qml/app/chilpa/controls/qml/Patterns"
import QtTest
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import app.chilpa
import app.chilpa.immersive
import app.chilpa.controls
import "../../qml/Patterns"

TestCase {
    name: "PlayerContext"
    when: windowShown
    visible: true
    width: 900
    height: 500
    PlayerLcd { id: lcd; width: 700 }
    function test_hidden_player_releases_art_and_stops_following_the_seek(){
        const cover=findChild(lcd,"playerCover"),seek=findChild(lcd,"playerSeek")
        lcd.visible=false
        compare(String(cover.source),"")
        const held=seek.position
        for(let i=0;i<4;i++){Player.position=11+i*.25;wait(30);compare(seek.position,held)}
        lcd.visible=true
        compare(seek.position,Player.position)
        compare(String(cover.source),String(Player.art))
    }
    function test_existing_quality_glyph_opens_now_with_mouse_and_keyboard() {
        lcd.y = 0
        const glyph = findChild(lcd,"playbackIndicator")
        verify(glyph.visible)
        AudioOutput.shown = false
        waitForRendering(glyph)
        mouseClick(glyph,glyph.width / 2,glyph.height / 2)
        compare(AudioOutput.shown,true); compare(AudioOutput.tab,"now")
        verify(!glyph.activeFocus, "a click left the focus ring over the glyph")
        AudioOutput.close()
        glyph.forceActiveFocus()
        for (const part of glyph.children)
            verify(!(part.visible && part.border && part.border.width > 0), "a ring is drawn over the glyph")
        keyClick(Qt.Key_Return)
        compare(AudioOutput.shown,true); compare(AudioOutput.tab,"now")
        AudioOutput.close()
    }
    function test_a_click_on_the_title_opens_the_track_information_once_it_is_closed_it_is_released() {
        lcd.y = 0
        const saved = Player.path
        Player.path = "/music/a.flac"
        const title = findChild(lcd, "playerTitleInfo").parent
        const host = findChild(lcd, "trackInfoHost")
        compare(host.active, false)
        // The words of another track slide in first.
        tryCompare(findChild(lcd, "trackShown").parent, "turning", false)
        waitForRendering(title)
        mouseClick(title, title.width / 2, title.height / 2)
        tryCompare(host, "active", true)
        tryCompare(host.item, "opened", true)
        host.item.close()
        tryCompare(host, "active", false)
        Player.path = saved
    }
    function test_the_cover_grows_on_hover_and_opens_now_playing_on_a_click() {
        lcd.width = 700
        lcd.y = 460
        waitForRendering(lcd)
        const cover = findChild(lcd, "playerCover")
        const preview = findChild(lcd, "playerCoverPreview")
        verify(cover !== null && preview !== null)
        verify(!preview.visible, "nothing over the bar at rest")
        mouseMove(cover, cover.width / 2, cover.height / 2)
        tryVerify(() => preview.visible, 1000, "hovered, the cover grows")
        compare(preview.width, 262, "250 and its frame")
        mouseMove(lcd, lcd.width - 4, lcd.height / 2)
        tryVerify(() => !preview.visible, 1000, "and leaves with the pointer")
        Immersive.open = false
        mouseClick(cover, cover.width / 2, cover.height / 2)
        compare(Immersive.open, true, "a click opens the immersive view")
        compare(Immersive.viewMode, 1)
        compare(Immersive.splitPanel, 4, "on Now Playing")
        Immersive.open = false
        lcd.y = 0
    }
    // With the bar along the window's top there is no room above the
    // cover: the preview opens under it, never over it, and stays open.
    function test_at_the_top_the_preview_opens_under_the_cover_and_holds() {
        lcd.width = 700
        lcd.y = 0
        waitForRendering(lcd)
        const cover = findChild(lcd, "playerCover")
        const preview = findChild(lcd, "playerCoverPreview")
        mouseMove(cover, cover.width / 2, cover.height / 2)
        tryVerify(() => preview.visible, 1000, "hovered, the cover grows")
        let closed = 0
        for (let frame = 0; frame < 20; ++frame) { wait(16); if (!preview.visible) closed++ }
        compare(closed, 0, "it does not blink")
        const top = preview.contentItem.mapToItem(cover, 0, 0).y - preview.padding
        verify(top >= cover.height, "under the cover, not over it: " + top)
        mouseMove(lcd, lcd.width - 4, lcd.height / 2)
        tryVerify(() => !preview.visible, 1000)
    }
    LyricsPanel { id: lyrics; width: 260; height: 400; y: 80 }
    function test_origin_aligns_with_both_context_labels() {
        for (const width of [400, 700]) {
            lcd.width = width
            waitForRendering(lcd)
            const origin = findChild(lcd, "playerOrigin")
            const artist = findChild(lcd, "playerArtist")
            const album = findChild(lcd, "playerAlbum")
            verify(origin.visible)
            Visit.sought = -1
            origin.clicked()
            compare(Visit.sought, Navigation.visit, "its list is asked for the playing track")
            Visit.sought = -1
            const center = origin.mapToItem(lcd, 0, origin.height / 2).y
            verify(Math.abs(center - artist.mapToItem(lcd, 0, artist.height / 2).y) < 1)
            verify(Math.abs(center - album.mapToItem(lcd, 0, album.height / 2).y) < 1)
        }
    }
    function test_prelude_only_hides_followed_timed_lyrics() {
        Player.lyricsJson = JSON.stringify({source:"Fixture",document:{timing:"line",lines:[{text:"First line", start_ms:10000}],layers:[]}})
        Player.lyricsSynced = true
        Player.position = 0
        const options = findChild(lyrics, "lyricsOptions")
        const prelude = findChild(lyrics, "lyricsPrelude")
        const lines = findChild(lyrics, "lyricsList")
        options.follow = true
        tryCompare(prelude, "visible", true)
        compare(lines.visible, false)
        options.follow = false
        tryCompare(prelude, "visible", false)
        compare(lines.visible, true)
        options.follow = true
        Player.position = 10
        tryCompare(prelude, "visible", false)
        Player.position = 0
        Player.lyricsSynced = false
        tryCompare(prelude, "visible", false)
        compare(lines.visible, true)
    }
}
