import QtQuick
import app.chilpa.queues
import "qrc:/qt/qml/app/chilpa/queues/qml/Patterns"
import QtTest
import app.chilpa
import app.chilpa.controls
import "qrc:/qt/qml/app/chilpa/queues/qml/Screens"

// Under the queue's art, three tabs: progress and quality, the lyrics as the
// player bar opens them, and what is known of the track and its record. The
// tools above the rows end where the rows do.
TestCase {
    name: "QueuePanel"
    when: windowShown
    visible: true
    width: 1500; height: 900
    ListenListScreen { id: page; anchors.fill: parent; visualizerFeed: feed; visualizationsReady: true }
    QtObject {
        id: feed
        property var bars: []
        property var energy: []
        property var waveform: []
        property var goniometer: []
        property var oscilloscope: []
        property bool capturing: false
        function setCompact(shown, mode) { capturing = shown }
    }


    function cleanup() { page.visible = true; panel().visualization = false; SettingsModel.keep("ui.queue.visualizer", "false"); AudioOutput.pathAnswer = "{}"; panel().show("playing"); panel().setOpen(true); choose(findChild(page, "queueColumns").usual); NowAbout.trackAnswer = ({}); NowAbout.albumAnswer = ({}) }
    function panel() { return findChild(page, "listenNow") }
    function shown(item, name) {
        let found = []
        const walk = node => { if (node.objectName === name && node.visible) found.push(node); for (const child of node.children || []) walk(child) }
        walk(item)
        return found
    }

    function test_the_tools_end_where_the_rows_do() {
        const search = findChild(page, "queueSearch"), list = findChild(page, "queueList")
        verify(search.visible && list.visible)
        const right = item => item.mapToItem(page, item.width, 0).x
        tryVerify(() => Math.abs(right(search) - right(list)) < 1, 1000, "search " + right(search) + " rows " + right(list))
    }
    // As the page beside the sidebar: the rows move whole and take their new
    // width once, when the panel has stopped.
    Connections { target: findChild(page, "queueList"); function onWidthChanged() { widths++ } }
    property int widths: 0
    function test_the_rows_are_laid_out_once_for_a_slide() {
        const list = findChild(page, "queueList"), wide = list.width, left = () => list.mapToItem(page, 0, 0).x
        for (const open of [false, true]) {
            const from = left()
            widths = 0
            panel().setOpen(open)
            tryVerify(() => Math.abs(left() - from) > 20, 1000, "it slides")
            compare(widths, 0, "still the width it had")
            tryVerify(() => (open ? list.width === wide : list.width > wide + 200))
            wait(200)
            compare(widths, 1)
        }
    }
    // Open by default; put away it leaves its room to the rows, builds and
    // reads nothing, and a button by the tabs brings it back.
    function test_the_panel_folds_and_comes_back() {
        const show = findChild(page, "queuePanelShow"), list = findChild(page, "queueList"), before = list.width
        verify(panel().visible && !show.visible, "open by default")
        mouseClick(findChild(page, "queuePanelHide"))
        tryVerify(() => !panel().visible && show.visible)
        compare(SettingsModel.kept("ui.queue.panel.open"), "false")
        verify(list.width > before + 200, "the rows take its room")
        verify(show.mapToItem(page, 0, 0).x < list.mapToItem(page, 0, 0).x + 1)
        const reads = AudioOutput.pathReads
        panel().refreshPath()
        panel().show("lyrics")
        verify(!findChild(page, "queuePanelLyrics").active, "folded lyrics are not built")
        compare(AudioOutput.pathReads, reads)
        mouseClick(show)
        verify(panel().visible && !show.visible)
        compare(SettingsModel.kept("ui.queue.panel.open"), "true")
        tryCompare(list, "width", before)
    }
    // It slides as the sidebars do, with what it draws in place until it is
    // out of sight; a window made narrower puts it away at once.
    function test_the_panel_slides_and_keeps_what_it_draws_until_it_is_gone() {
        const strip = findChild(page, "queuePanelStrip"), list = findChild(page, "queueList"), animation = findChild(page, "queueVisualization")
        tryCompare(strip, "out", 1)
        panel().visualization = true
        tryVerify(() => animation.item !== null)
        const drawn = animation.item, full = panel().width, narrow = list.width
        let widths = [], kept = true
        const note = () => { widths.push(strip.width); if (strip.width > 0) kept = kept && animation.item === drawn && panel().width === full }
        strip.widthChanged.connect(note)
        panel().setOpen(false)
        verify(strip.width > 0, "it does not vanish")
        tryVerify(() => !panel().visible)
        strip.widthChanged.disconnect(note)
        verify(widths.some(width => width > 0 && width < full), "it passed through the middle: " + widths)
        verify(kept, "nothing in it was rebuilt or squeezed on the way")
        compare(animation.item, null)
        verify(list.width > narrow)
        panel().setOpen(true)
        tryCompare(strip, "out", 1)
        tryCompare(list, "width", narrow)
        page.anchors.fill = undefined
        page.width = 700
        compare(strip.out, 0)
        page.width = 1500
        compare(strip.out, 1)
        page.anchors.fill = page.parent
    }
    function choose(names) { findChild(page, "queueColumns").chosen(names) }
    function test_the_listener_chooses_the_columns() {
        const list = findChild(page, "queueList"), tracks = findChild(page, "queueTracks"), cols = list.columns
        tracks.clear()
        tracks.append({ trackId: 7, rowKind: 0, number: 1, title: "Song", artist: "Band", album: "Album", composer: "Writer", format: "FLAC", bitDepth: 24, sampleRate: 96000,
            sourceName: "Local", duration: "3:00", plays: 0, quality: "FLAC 24/96", tier: 3, available: true, playing: false, selected: false, headerLabel: "", headerMeta: "", art: "" })
        QueueFacts.known = {7: {genre: "Jazz", label: "Blue Note", year: "1959"}}
        for (const name of ["index", "sourceWidth", "rating", "quality", "favorite", "time"]) verify(cols[name] > 0, name + " is there at first")
        for (const name of ["composer", "genre", "label", "year", "format", "bits", "rate"]) compare(cols[name], 0, name)
        const asked = QueueFacts.asked.length
        choose(["composer", "format", "bits", "rate"])
        for (const name of ["sourceWidth", "rating", "quality", "favorite"]) compare(cols[name], 0, name + " can be hidden")
        verify(!cols.showIndex && cols.time > 0)
        for (const name of ["composer", "format", "bits", "rate"]) verify(cols[name] > 0, name)
        wait(0)
        compare(QueueFacts.asked.length, asked, "nothing is read for columns a row already carries")
        choose(["composer", "genre", "label", "year", "quality"])
        tryVerify(() => QueueFacts.asked.length === asked + 1)
        compare(QueueFacts.asked[asked], page.selectedQueue)
        list.rows.forceLayout()
        const row = list.rows.itemAtIndex(0)
        const said = name => shown(row, "trackFact-" + name).map(text => text.text)
        tryVerify(() => said("genre").length === 1)
        compare([said("composer")[0], said("genre")[0], said("label")[0], said("year")[0]], ["Writer", "Jazz", "Blue Note", "1959"])
        verify(cols.titleW >= cols.least && cols.artistW >= cols.least && cols.albumW >= cols.least)
        compare(JSON.parse(SettingsModel.kept("ui.queue.columns")).length, 5)
        const forgotten = QueueFacts.forgotten
        choose(["index", "source", "rating", "quality", "favorite"])
        tryVerify(() => QueueFacts.forgotten > forgotten)
        tracks.clear()
    }
    // More than fit scroll sideways and nothing is squeezed out.
    function test_every_column_at_once_scrolls_sideways() {
        const sheet = findChild(page, "queueSheet"), cols = findChild(page, "queueList").columns
        verify(sheet.contentWidth === sheet.width)
        const button = findChild(page, "queueColumns")
        choose(button.options.map(option => option.name))
        verify(sheet.contentWidth > sheet.width, sheet.contentWidth + " in " + sheet.width)
        for (const name of ["titleW", "artistW", "albumW"]) verify(cols[name] >= cols.least - 1, name + " " + cols[name])
        sheet.contentX = sheet.contentWidth - sheet.width
        const menu = cols.moreX + cols.more - sheet.contentX
        verify(menu <= sheet.width + 1, "the row's menu is reached")
        choose(button.usual)
        sheet.contentX = 0
    }
    function test_clearing_the_queue_runs_immediately() {
        ListenList.lastAction = ""
        findChild(page,"clearQueue").clicked()
        compare(ListenList.lastAction,"clear")
        compare(findChild(page,"queueClearConfirmation"),null)
    }

    function test_three_tabs_and_the_one_in_view_is_kept() {
        const tabs = findChild(page, "queuePanelTabs")
        verify(tabs.visible, "the panel shows on a wide page")
        compare(tabs.current, 0)
        verify(findChild(page, "queuePanelPlaying").visible, "progress and quality first")
        verify(!findChild(page, "queuePanelLyrics").active, "the lyrics are not built while hidden")
        tabs.activated(1)
        tryVerify(() => findChild(page, "queuePanelLyrics").item !== null)
        verify(!findChild(page, "queuePanelPlaying").visible)
        verify(findChild(page, "queuePanelLyrics").item.closable === false, "a tab has nothing to close")
        tabs.activated(2)
        compare(SettingsModel.kept("ui.queue.panel"), "about")
        tryVerify(() => findChild(page, "queuePanelAbout").item !== null)
        verify(!findChild(page, "queuePanelLyrics").active)
    }

    function test_visualization_toggle_cycles_and_releases_the_consumer() {
        const toggle = findChild(page, "queueVisualizationToggle")
        const animation = findChild(page, "queueVisualization")
        compare(animation.active, false)
        verify(toggle.enabled)
        const idleGlyph = toggle.glyph
        mouseClick(toggle)
        tryVerify(() => animation.item !== null)
        compare(SettingsModel.kept("ui.queue.visualizer"), "true")
        verify(toggle.glyph !== idleGlyph)
        animation.item.cycleRequested(5)
        compare(panel().visualizationMode, 5)
        compare(SettingsModel.kept("ui.queue.visualizer.mode"), "5")
        panel().show("about")
        tryCompare(animation, "item", null)
        compare(feed.capturing, false)
        panel().show("playing")
        tryVerify(() => animation.item !== null)
        compare(animation.item.mode, 5)
        mouseClick(toggle)
        tryCompare(animation, "item", null)
        compare(feed.capturing, false)
    }

    function test_signal_path_moves_up_without_animation_and_reads_only_while_shown() {
        AudioOutput.pathAnswer = JSON.stringify({status:"unverified",summary:"Path unverified",stages:[
            {label:"Source",value:"FLAC 24/96"},{label:"Device",value:"Fixture DAC",mode:"Mode not reported"}]})
        panel().refreshPath()
        const host = findChild(page, "queueSignalPathHost")
        tryVerify(() => host.item !== null)
        compare(findChild(host.item, "queueSignalPathStatus").text, "Path unverified")
        const without = host.y
        panel().toggleVisualization()
        tryVerify(() => host.y > without)
        panel().toggleVisualization()
        tryCompare(host, "y", without)
        const reads = AudioOutput.pathReads
        page.visible = false
        page.tick()
        compare(AudioOutput.pathReads, reads)
        compare(host.item, null)
        page.visible = true
        tryVerify(() => host.item !== null)
        verify(AudioOutput.pathReads > reads)
    }

    // The lyrics fill the column with no header, keep a size of their own,
    // Small at first, and have their settings at the end of the tabs' row.
    function test_the_lyrics_tab_is_only_the_lines_with_its_settings_by_the_tabs() {
        const button = findChild(page, "queueLyricsOptions")
        verify(!button.visible, "only beside the lyrics")
        findChild(page, "queuePanelTabs").activated(1)
        let lyrics = null
        tryVerify(() => { lyrics = findChild(page, "queuePanelLyrics").item; return lyrics !== null && button.visible })
        compare(findChild(lyrics, "lyricsList").width, lyrics.width, "edge to edge")
        verify(!findChild(lyrics, "lyricsOptionsButton").visible, "no header saying the track a third time")
        const options = findChild(lyrics, "lyricsOptions")
        compare(options.size, "s")
        options.choose("size", "l")
        compare([SettingsModel.kept("ui.lyrics.size.queue"), SettingsModel.kept("ui.lyrics.size") || ""], ["l", ""], "the sidebar's size is not touched")
        mouseClick(button)
        tryVerify(() => lyrics.optionsOpen && button.checked)
        lyrics.toggleOptions()
        tryVerify(() => !lyrics.optionsOpen)
        options.choose("size", "s")
    }

    // The track by default, the record on request; who said it, and where.
    function test_about_tells_the_track_and_its_record() {
        NowAbout.trackAnswer = {loading: false, facts: [{label: "Composer", value: "Bill Berry"}], credits: [{name: "Peter Buck", roles: "guitar"}],
            origin: "MusicBrainz", link: "https://musicbrainz.org/recording/x"}
        NowAbout.albumAnswer = {loading: false, facts: [], credits: [], description: "A review", origin: "Fixture"}
        findChild(page, "queuePanelTabs").activated(2)
        let about = null
        tryVerify(() => { about = findChild(page, "queuePanelAbout").item; return about !== null })
        compare(about.part, "track")
        compare(about.facts.length, 1)
        compare(about.credits[0].name, "Peter Buck")
        verify(findChild(about, "queueAboutLink").visible, "MusicBrainz's page can be opened")
        findChild(about, "queueAboutParts").activated(1)
        compare(about.part, "album")
        verify(findChild(about, "queueAboutDescription").visible)
        compare(findChild(about, "queueAboutDescription").text, "A review")
        verify(!findChild(about, "queueAboutLink").visible)
        NowAbout.albumAnswer = {loading: false}
        findChild(about, "queueAboutParts").activated(0)
        findChild(about, "queueAboutParts").activated(1)
        tryVerify(() => findChild(about, "queueAboutNothing").visible, 1000, "nothing known says so")
    }
}
