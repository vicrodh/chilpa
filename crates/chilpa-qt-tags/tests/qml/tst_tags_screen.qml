import QtQuick
import QtTest
import app.chilpa
import app.chilpa.tags
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Screens"

// The tags screen: the cloud and what does not fit, a pick that narrows it
// and what can be done with the pick, View all, the occasion lists, and the
// analyzer's invitation when it is not there.
TestCase {
    name: "TagsScreen"
    when: windowShown
    visible: true
    width: 1200
    height: 900

    Component { id: screenOf; TagsScreen { width: 1200; height: 900 } }

    function init() {
        Tags.asked.length = 0
        Tags.moodState = "absent"
        SettingsModel.preferences = ({})
        Navigation.went = []
    }

    function test_the_cloud_shows_its_words_and_counts_what_does_not_fit() {
        const page = createTemporaryObject(screenOf, this)
        tryVerify(() => findChild(page, "tagWord1") !== null)
        verify(findChild(page, "tagWord1").visible)
        compare(findChild(page, "tagWord2").text, "Para manejar")
        verify(findChild(page, "tagsViewAll").text.indexOf("1") >= 0, "it says one is not shown")
        verify(!findChild(page, "tagsPick").visible, "nothing picked, no pick bar")
    }

    function test_a_pick_narrows_the_cloud_and_can_be_played() {
        const page = createTemporaryObject(screenOf, this)
        tryVerify(() => findChild(page, "tagWord1") !== null)
        mouseClick(findChild(page, "tagWord1"))
        compare(page.picked, [1])
        verify(Tags.asked.indexOf("cloud:[1]") >= 0, "the cloud is read again for the pick: " + Tags.asked.join(" | "))
        wait(50)
        const bar = findChild(page, "tagsPick")
        verify(bar.visible)
        compare(findChild(bar, "tagPickNames").text, "Nocturna")
        mouseClick(findChild(bar, "tagPickPlay"))
        verify(Tags.asked.indexOf("play:[1]:false") >= 0)
    }

    function test_show_in_library_asks_for_the_tag_as_it_is_kept() {
        const page = createTemporaryObject(screenOf, this)
        page.toggle(2)
        wait(50)
        mouseClick(findChild(page, "tagPickLibrary"))
        compare(Library.queryText, "tag:\"Para manejar\"")
        compare(Navigation.page, "library")
    }

    function test_view_all_lists_every_tag() {
        const page = createTemporaryObject(screenOf, this)
        tryVerify(() => findChild(page, "tagsViewAll") !== null)
        mouseClick(findChild(page, "tagsViewAll"))
        compare(page.mode, "all")
        verify(findChild(page, "tagsAll").visible)
        verify(findChild(page, "tagBar3") !== null, "a mood word is in its column")
        wait(50)
        mouseClick(findChild(page, "tagsBackToCloud"))
        compare(page.mode, "cloud")
    }

    function test_without_the_analyzer_the_card_invites_to_install_it() {
        const page = createTemporaryObject(screenOf, this)
        const invite = findChild(page, "moodInviteAction")
        verify(invite.visible)
        mouseClick(invite)
        compare(Navigation.went, ["settings", "plugins"])
    }

    function test_turned_on_but_never_analyzed_it_sends_to_the_library_settings() {
        Tags.moodState = "setup"
        const page = createTemporaryObject(screenOf, this)
        mouseClick(findChild(page, "moodInviteAction"))
        compare(Navigation.went, ["settings", "library"])
    }

    function test_with_the_analyzer_ready_nothing_is_offered_to_install() {
        Tags.moodState = "ready"
        const page = createTemporaryObject(screenOf, this)
        verify(!findChild(page, "moodInvite").visible)
        verify(Tags.asked.indexOf("suggest") >= 0, "suggestions are asked for")
    }

    function test_an_occasion_list_is_made_from_the_pick() {
        const page = createTemporaryObject(screenOf, this)
        page.toggle(1)
        wait(50)
        mouseClick(findChild(page, "tagPickSave"))
        const builder = findChild(page, "occasionBuilder")
        tryVerify(() => builder.opened)
        compare(builder.allOf, [1])
        builder.name = "Night"
        mouseClick(findChild(builder, "occasionSave"))
        const saved = Tags.asked.filter(a => a.indexOf("save:") === 0)
        compare(saved.length, 1)
        compare(JSON.parse(saved[0].slice(5)).all_of, [1])
        compare(JSON.parse(saved[0].slice(5)).name, "Night")
    }
}
