import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import "../../qml/Components"

TestCase {
    name: "SidebarEntryChoices"
    when: windowShown
    width: 480
    height: 600
    visible: true
    property string sent: ""
    LibraryDestinations { id: destinations }
    LibraryDestinations { id: gated; layout: "home,tags,slopLists" }
    SidebarEntryChoices { id: choices; width: 400; onChanged: (value) => sent = value }

    function init() {
        sent = ""
        Prefs.collectionsOn = false
        Prefs.moodsOn = false
        choices.value = "home,library,artists,albums,tracks,genres,tags,composers,compositions,folders,openMedia,deviceSync"
        // A new value rebuilds the rows, and the column places them at its next
        // polish. A click before that lands on the last row stacked at the top.
        waitForPolish(choices)
    }

    function test_moving_an_entry_sends_the_whole_layout() {
        mouseClick(findChild(choices, "sidebarEntryDown-home"))
        compare(sent, "library,home,artists,albums,tracks,genres,tags,composers,compositions,folders,openMedia,deviceSync")
    }

    function test_turning_one_off_sends_it_with_a_dash() {
        findChild(choices, "sidebarEntryToggle-composers").toggled(false)
        compare(sent, "home,library,artists,albums,tracks,genres,tags,-composers,compositions,folders,openMedia,deviceSync")
    }

    function test_the_last_entry_shown_cannot_be_turned_off() {
        choices.value = "-home,-library,-artists,-albums,tracks,-genres,-tags,-composers,-compositions,-folders,-openMedia,-deviceSync"
        compare(findChild(choices, "sidebarEntryToggle-tracks").enabled, false)
        verify(findChild(choices, "sidebarEntryToggle-tracks").opacity < 1)
        compare(findChild(choices, "sidebarEntryToggle-home").enabled, true)
    }

    // Must match ENTRIES in crates/chilpa-api/src/sidebar_entries.rs.
    function test_the_ids_match_the_facade_entries() {
        Prefs.collectionsOn = true
        Prefs.moodsOn = true
        compare(destinations.all.map(e => e.screen).join(","), "home,library,artists,albums,tracks,playlistManager,collections,labels,genres,moods,tags,slopLists,composers,compositions,folders,openMedia,deviceSync")
    }

    // Off, Collections is nowhere, not even in a layout that names it; on,
    // it is an entry like any other.
    function test_collections_is_an_entry_only_while_it_is_on() {
        const ids = entries => entries.map(e => e.screen).join(",")
        const layout = "home,-collections,tags"
        for (const on of [false, true]) {
            Prefs.collectionsOn = on
            compare(destinations.all.some(e => e.screen === "collections"), on)
            compare(destinations.choices.some(e => e.screen === "collections"), on, "the layout nobody changed")
            compare(destinations.entries.some(e => e.screen === "collections"), on)
            choices.value = layout
            waitForPolish(choices)
            compare(ids(choices.rows), on ? "home,collections,tags" : "home,tags")
            compare(findChild(choices, "sidebarEntryToggle-collections") !== null, on)
        }
        findChild(choices, "sidebarEntryToggle-collections").toggled(true)
        compare(sent, "home,collections,tags")
    }

    // Moods is turned on while Chilpa runs: its entry comes and goes.
    function test_moods_is_an_entry_only_while_it_is_on() {
        gated.layout = "home,moods,tags"
        const seen = () => gated.entries.map(e => e.screen).join(",")
        compare(seen(), "home,tags")
        Prefs.moodsOn = true
        compare(seen(), "home,moods,tags")
        compare(gated.entries[1].text, "Moods")
        Prefs.moodsOn = false
        compare(seen(), "home,tags")
        gated.layout = "home,tags,slopLists"
    }

    // AI Lists is a choice in Settings, and in the sidebar only while its
    // plugin runs.
    function test_an_entry_with_a_condition_shows_only_while_it_holds() {
        compare(gated.choices.map(e => e.screen).join(","), "home,tags,slopLists")
        compare(gated.entries.map(e => e.screen).join(","), "home,tags")
        gated.extra = { slopLists: true }
        compare(gated.entries.map(e => e.screen).join(","), "home,tags,slopLists")
    }

    // The sidebar already lists the playlists: their page is a choice like
    // any other, off until it is asked for.
    function test_the_playlists_page_is_a_choice_that_starts_off() {
        const screens = () => destinations.entries.map(e => e.screen)
        compare(destinations.choices.map(e => e.screen).indexOf("playlistManager"), 5)
        verify(!screens().includes("playlistManager") && !destinations.playlistsShown)
        choices.value = "home,tracks,-playlistManager,genres"
        waitForPolish(choices)
        findChild(choices, "sidebarEntryToggle-playlistManager").toggled(true)
        compare(sent, "home,tracks,playlistManager,genres")
        gated.layout = sent
        compare(gated.entries.map(e => e.screen).join(","), sent)
        verify(gated.playlistsShown)
        gated.layout = "home,tags,slopLists"
    }

    function test_the_ends_cannot_move_past_the_edge() {
        compare(findChild(choices, "sidebarEntryUp-home").enabled, false)
        compare(findChild(choices, "sidebarEntryDown-deviceSync").enabled, false)
    }
}
