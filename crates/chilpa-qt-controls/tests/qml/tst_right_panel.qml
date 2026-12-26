import QtQuick
import QtTest
import app.chilpa
import app.chilpa.details
import app.chilpa.kit
import app.chilpa.sources
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Components"
import "../../qml/Patterns"

// The three panels in their card: where each one lands, and what a closed or
// folded one costs.
TestCase {
    id: suite
    name: "RightPanel"
    when: windowShown
    visible: true
    width: 320
    height: 900

    RightPanel { id: card; width: 300; height: 900 }
    WindowActions { id: actions; controls: suite; commandBar: suite; sheet: suite; settings: suite }

    function init() { opened(""); Details.front = ""; Details.beside = 0; Details.first = 0; Details.second = 0; Details.shares = []; SettingsModel.queueShare = 0; card.height = 900; DetailsRecords.records = {} }
    function cleanup() { opened("") }
    function opened(which) {
        const names = which.split(" ")
        SettingsModel.queueOpen = names.includes("queue"); SettingsModel.lyricsOpen = names.includes("lyrics"); Details.open = names.includes("details")
    }
    function part(name) { return findChild(card, name) }
    function box(name) { const item = part(name); return item.visible ? [item.y, item.height] : null }
    function boxes() { return ["rightPanelQueue", "rightPanelLyrics", "rightPanelDetails"].map(box) }

    function test_each_panel_lands_where_the_plan_says() {
        opened("details"); compare(boxes(), [null, null, [0, 900]])
        opened("queue details"); compare(boxes(), [[0, 450], null, [450, 450]])
        opened("queue lyrics details"); compare(boxes(), [[0, 300], [300, 300], [600, 300]])
        opened("queue lyrics"); compare(boxes(), [[0, 450], [450, 450], null])
    }

    function test_a_low_card_folds_the_details_and_their_title_brings_them_back() {
        opened("queue lyrics details"); card.height = 720
        compare(boxes(), [[0, 340], [340, 340], null])
        const title = part("folded_details")
        verify(title.visible)
        compare([title.y, title.height], [680, Metrics.panelHeader])
        compare(findChild(title, "foldedHead").mapToItem(card, 0, 0).x, 0, "its title starts where the open ones do")
        verify(!findChild(title, "foldedEnd").visible, "nothing under it")
        mouseClick(title, 40, 20)
        compare(boxes(), [[0, 340], null, [380, 340]])
        verify(findChild(part("folded_lyrics"), "foldedEnd").visible, "a line between it and the panel under it")
        compare(box("folded_lyrics"), [340, Metrics.panelHeader])
        mouseClick(part("folded_lyrics"), 40, 20)
        compare(boxes(), [[0, 340], [340, 340], null])
        mouseClick(findChild(title, "foldedClose"))
        compare(Details.open, false, "a folded panel closes from its title")
        compare(boxes(), [[0, 360], [360, 360], null])
    }

    // A station or an episode takes the place of the lyrics, under its title.
    function test_folded_what_a_station_says_keeps_its_title() {
        opened("queue lyrics details"); card.height = 720; Details.front = "details"
        const title = part("folded_lyrics")
        verify(title.visible)
        compare(title.title, "Lyrics")
        for (const [medium, live, said] of [["radio", true, "On air"], ["podcasts", false, "Episode notes"], ["podcasts", true, "On air"]]) {
            Sources.show({ medium: medium, playing_entry: { key: "x", title: "X", live: live } })
            compare(title.title, said)
        }
        Sources.show({ medium: "", playing_entry: null })
        compare(title.title, "Lyrics")
    }

    function test_closed_or_folded_nothing_reads_the_record() {
        opened("queue lyrics"); compare(DetailsRecords.readers, 0)
        opened("queue lyrics details"); compare(DetailsRecords.readers, 1)
        card.height = 720; compare(DetailsRecords.readers, 0)
        card.height = 900; compare(DetailsRecords.readers, 1)
        card.visible = false; compare(DetailsRecords.readers, 0)
        card.visible = true
        opened(""); tryVerify(() => DetailsRecords.readers === 0)
    }

    function test_a_divider_keeps_the_share_of_its_own_arrangement() {
        opened("queue lyrics")
        const seam = part("seam_queue")
        seam.started(); seam.moved(90); seam.released()
        compare(SettingsModel.queueShare, 600)
        compare(Details.shares, [])
        opened("queue lyrics details")
        verify(part("seam_lyrics").visible)
        seam.started(); seam.moved(45); seam.released()
        compare(SettingsModel.queueShare, 600, "the pair keeps the split it had")
        compare(Details.shares, [["first", 383], ["second", 283]])
        opened("queue lyrics"); compare(boxes()[0], [0, 540])
    }

    function test_the_shortcut_turns_it_as_it_turns_the_lyrics() {
        actions.run("ui.details", {})
        compare(Details.open, true)
        actions.run("ui.details", {})
        compare(Details.open, false)
    }
}
