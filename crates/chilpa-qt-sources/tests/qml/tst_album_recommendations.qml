import QtQuick
import QtTest
import app.chilpa
import app.chilpa.sources
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Patterns"

// #84: a source's suggestions under a record take two rows of one rail. Both
// rows scroll together and the header still pages one view of columns.
TestCase {
    id: test
    name: "AlbumRecommendations"
    when: windowShown
    visible: true
    width: 1000; height: 800
    readonly property string record: "fixture native:album:7"
    function init() {
        Sources.pages = {[record]: JSON.stringify({shelves: [
            {id: "also", items: Array.from({length: 17}, (_, index) => ({ref: "album:" + index}))},
            {id: "few", items: Array.from({length: 3}, (_, index) => ({ref: "album:" + index}))}
        ]})}
    }
    Component {
        id: page
        Flickable {
            id: viewport
            property alias recommendations: recommendations
            width: test.width; height: test.height
            contentWidth: width; contentHeight: recommendations.height + height
            clip: true
            AlbumRecommendations { id: recommendations; width: parent.width; albumId: 7; viewport: viewport }
        }
    }
    Component {
        id: plainShelf
        SourceShelf { width: test.width }
    }
    function open(id) {
        const view = createTemporaryObject(page, test)
        view.recommendations.shelves = [{id: id, title: "You may also like", key: record + "|" + id}]
        let shelf = null
        tryVerify(() => (shelf = suggestions(view.recommendations)) !== null && shelf.ready && shelf.visible)
        return {view: view, shelf: shelf, rail: findChild(shelf, "sourceShelfRail")}
    }
    function suggestions(recommendations) {
        for (const child of recommendations.children)
            if (child.section && child.section.key && child.section.key.startsWith(record + "|")) return child
        return null
    }
    // The grid's rows as laid out, top first.
    function rows(shelf) {
        const view = findChild(shelf, "albumGridView")
        return Array.from(view.contentItem.children).filter(item => item.first !== undefined && item.visible).sort((a, b) => a.y - b.y)
    }
    function cards(row) {
        return Array.from(row.children).filter(item => item.at !== undefined && item.visible).sort((a, b) => a.x - b.x)
    }
    function test_suggestions_past_one_view_take_two_rows_that_scroll_together() {
        const {shelf, rail} = open("also")
        tryVerify(() => rows(shelf).length === 2)
        compare(shelf.viewportColumns, 4)
        compare(shelf.railColumns, 9)
        const [top, bottom] = rows(shelf)
        compare([top.first, top.span, bottom.first, bottom.span], [0, 9, 9, 8])
        compare(rail.contentWidth, Metrics.cardRing * 2 + 9 * CardLayout.cardWidth + 8 * Metrics.gridGap)
        verify(rail.interactive)
        compare(bottom.x, top.x)
        verify(bottom.y >= top.y + CardLayout.cardHeight + Metrics.gridGap)
        verify(bottom.mapToItem(rail, 0, bottom.height).y + Metrics.cardRing <= rail.height,
            "The second row and its selection ring must fit inside the clipped rail")
    }
    function test_the_second_row_continues_the_first_row_by_row() {
        const {shelf} = open("also")
        tryVerify(() => rows(shelf).length === 2 && cards(rows(shelf)[1]).length === 8)
        const [top, bottom] = rows(shelf).map(cards)
        compare(top.map(card => card.at), [0, 1, 2, 3, 4, 5, 6, 7, 8])
        compare(bottom.map(card => card.at), [9, 10, 11, 12, 13, 14, 15, 16])
        compare(bottom[0].x, top[0].x)
        compare(bottom[0].albumId, -10)
    }
    function test_the_header_steps_one_view_of_columns() {
        const {shelf, rail} = open("also")
        tryVerify(() => rows(shelf).length === 2 && rail.contentWidth > rail.width)
        const header = findChild(shelf, "shelfHeader"), next = findChild(shelf, "shelfForward"), previous = findChild(shelf, "shelfBack")
        verify(header.paged)
        verify(next.enabled && !header.canBack)
        compare(shelf.step, 4 * (CardLayout.cardWidth + Metrics.gridGap))
        next.clicked()
        compare(rail.contentX, shelf.step)
        const [top, bottom] = rows(shelf)
        compare(bottom.mapToItem(rail, 0, 0).x, top.mapToItem(rail, 0, 0).x)
        next.clicked()
        compare(rail.contentX, shelf.farthest)
        verify(!header.canForward)
        previous.clicked()
        compare(rail.contentX, shelf.farthest - shelf.step)
    }
    function test_suggestions_that_fit_keep_one_row() {
        const {shelf, rail} = open("few")
        tryVerify(() => rows(shelf).length === 1 && rows(shelf)[0].span === 3)
        compare(shelf.railRowsShown, 1)
        compare(rail.height, CardLayout.cardHeight + Metrics.cardRing * 2 + Metrics.gap8)
        verify(!rail.interactive)
        verify(!findChild(shelf, "shelfHeader").paged)
    }
    // Covers are asked for by a row on screen; the second row waits for the page.
    function test_the_second_row_waits_for_the_viewport() {
        const {view, shelf} = open("also")
        tryVerify(() => rows(shelf).length === 2)
        const bottom = rows(shelf)[1]
        view.height = bottom.mapToItem(view.contentItem, 0, 0).y - Metrics.gap8
        verify(rows(shelf)[0].onScreen)
        verify(!bottom.onScreen)
        view.contentY = Metrics.gap16
        tryVerify(() => bottom.onScreen)
    }
    function test_other_shelves_keep_one_row() {
        const {view} = open("also")
        let sameArtist = null
        for (const child of view.recommendations.children) if (child.modelKind === "sameArtist") sameArtist = child
        compare(sameArtist.railRows, 1)
        const shelf = createTemporaryObject(plainShelf, test, {section: {title: "Records", key: record + "|also"}})
        tryVerify(() => shelf.ready && rows(shelf).length === 1)
        compare(rows(shelf)[0].span, 17)
        compare(shelf.railRowsShown, 1)
        shelf.railRows = 2
        shelf.section = {title: "Ranked", key: record + "|also", presentation: "ranked"}
        compare(shelf.railRowsShown, 1)
    }
}
