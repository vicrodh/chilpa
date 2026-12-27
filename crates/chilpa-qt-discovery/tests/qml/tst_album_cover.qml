import QtQuick
import QtTest
import app.chilpa
import app.chilpa.artwork
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Patterns"

// What moves over the cover of a record's page.
TestCase {
    id: test
    name: "AlbumCover"
    when: windowShown
    visible: true
    width: 1100
    height: 600

    Component {
        id: page
        ListView {
            id: list
            property alias hero: hero
            width: 1100
            height: 600
            model: 40
            header: Item { width: 1100; height: 400 }
            delegate: Item { width: 1100; height: 50 }
            // The page's header is made elsewhere and put here, as it is there.
            AlbumHero {
                id: hero
                parent: list.headerItem || list.contentItem
                width: 1000
                detail: AlbumDetailModel { selectedId: 17; title: "Album" }
            }
        }
    }

    function init() { failOnWarning(/ReferenceError|TypeError|Binding loop/) }

    function test_it_is_of_the_record_shown_and_as_large_as_its_cover() {
        const made = createTemporaryObject(page, test)
        const moving = findChild(made, "albumMovingCover"), still = findChild(made, "albumCover")
        verify(moving)
        compare(moving.album, 17)
        compare([moving.width, moving.height], [still.width, still.height])
        compare(moving.corners, still.corners)
        // Another edition of the record has a cover of its own.
        made.hero.detail.selectedId = 18
        compare(moving.album, 18)
        const before = moving.chosenRev
        Artwork.rev++
        compare(moving.chosenRev, before + 1)
    }

    function test_it_is_there_only_while_the_cover_is_in_view() {
        const made = createTemporaryObject(page, test)
        const moving = findChild(made, "albumMovingCover"), still = findChild(made, "albumCover")
        tryCompare(moving, "visible", true)
        const top = made.contentY
        made.contentY = top + still.height - 1
        verify(moving.visible, "a line of it is left")
        made.contentY = top + still.height + 60
        verify(!moving.visible)
        made.contentY = top
        verify(moving.visible)
    }

    function test_it_follows_a_head_that_moves_while_the_page_stays() {
        const made = createTemporaryObject(page, test)
        const moving = findChild(made, "albumMovingCover")
        tryCompare(moving, "visible", true)
        made.hero.y = -600
        verify(!moving.visible, "pushed out by what is over it")
        made.hero.y = 0
        verify(moving.visible)
        const at = made.contentY
        made.headerItem.height += 800
        tryVerify(() => made.headerItem.y < at)
        compare(made.contentY, at)
        verify(!moving.visible, "the header grew upwards")
    }

    function test_a_click_on_it_is_a_click_on_the_cover() {
        const made = createTemporaryObject(page, test)
        const still = findChild(made, "albumCover")
        let asked = 0
        made.hero.artwork.connect(() => ++asked)
        waitForRendering(made)
        mouseClick(still, still.width / 2, still.height / 2)
        compare(asked, 1)
    }
}
