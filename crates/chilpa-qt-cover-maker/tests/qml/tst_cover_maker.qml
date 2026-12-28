import QtQuick
import QtTest
import QtCore
import app.chilpa.artwork
import app.chilpa.cover.maker
import "../../qml/Components"
import "../../qml/Patterns"

TestCase {
    id: test
    name: "CoverMaker"
    when: windowShown
    visible: true
    width: 1100
    height: 760

    CoverMakerModal { id: dialog }
    MouseArea {
        id: under
        property int clicks: 0
        property int keys: 0
        anchors.fill: parent
        onClicked: clicks++
        Keys.onPressed: keys++
    }
    CoverMakerHost { id: host; anchors.fill: parent }
    SignalSpy { id: kept; target: dialog; signalName: "kept" }
    CoverDrawing { id: drawing; width: 200; height: 200 }
    CoverExport { id: paper }
    SignalSpy { id: drawn; target: paper; signalName: "drawn" }
    SignalSpy { id: failed; target: paper; signalName: "failed" }

    readonly property var dusk: ({ bg: "#2b1055", ink: "#ffe3a8", hot: "#ff7a59" })
    function recipe(more) {
        return Object.assign({ version: 1, layout: "fan", covers: ["/a.png", "/b.png", "/c.png"], title: "Night Drive", font: "clean", place: "bottom", palette: dusk, finish: "original", seed: 0 }, more)
    }
    function subject(more) {
        return Object.assign({ title: "Night Drive", covers: ["/a.png", "/b.png", "/c.png"], recipe: recipe(), palettes: [dusk, { bg: "#111318", ink: "#f7f3ea", hot: "#f7d23e" }], made: false }, more)
    }
    function show(what) {
        CoverMaker.subject = what || subject()
        dialog.show("playlist", 7)
        tryCompare(dialog, "opened", true)
        const studio = findChild(dialog.contentItem, "coverStudio")
        verify(studio)
        waitForRendering(studio)
        return studio
    }
    function all(item, name) {
        let found = item.objectName === name && item.visible ? [item] : []
        for (const child of item.children) found = found.concat(all(child, name))
        return found
    }
    function calls(name) { return CoverMaker.calls.filter(call => call[0] === name) }
    function init() { CoverMaker.calls = []; kept.clear(); drawn.clear(); failed.clear() }
    function cleanup() { dialog.close(); tryCompare(dialog, "visible", false); drawing.scene = null }

    function test_each_title_face_is_the_one_it_names_data() {
        return [{ tag: "poster", family: "Anton" }, { tag: "serif", family: "DM Serif Display" }, { tag: "wide", family: "Unbounded" }, { tag: "marker", family: "Permanent Marker" }]
    }
    function test_each_title_face_is_the_one_it_names(data) {
        tryCompare(CoverFonts[data.tag], "status", FontLoader.Ready)
        compare(CoverFonts.family(data.tag), data.family)
    }
    function test_each_piece_stands_where_its_scene_says() {
        drawing.scene = CoverMaker.drawn(recipe({ covers: ["/a.png", "/b.png"] }))
        const pieces = all(drawing, "coverTile")
        compare(pieces.length, 2)
        compare([pieces[1].x, pieces[1].y, pieces[1].width, pieces[1].height], [100, 50, 100, 100])
        drawing.scene = CoverMaker.drawn(recipe({ covers: ["/b.png", "/c.png"] }))
        compare(pieces[0].tile.cover, "/b.png", "the piece that was there takes the other cover")
    }
    function test_a_title_wider_than_expected_is_drawn_smaller_and_never_cut() {
        drawing.scene = CoverMaker.drawn(recipe({ title: "A very long title that no face could fit" }))
        const block = findChild(drawing, "coverTitle")
        verify(block.scale < 1)
        verify(block.implicitWidth * block.scale <= 200 * 0.86 + 0.5)
        const left = block.mapToItem(drawing, 0, 0).x
        verify(Math.abs(left - 14) < 0.5, "from its margin: " + left)
    }
    function test_a_cover_that_cannot_be_read_does_not_hold_the_file() {
        paper.draw(CoverMaker.drawn(recipe({ covers: ["/not/there.png"] })), "/nowhere/at/all/cover.png")
        tryCompare(failed, "count", 1, 5000, "a folder that is not there is said")
        compare(paper.busy, false)
        paper.draw(CoverMaker.drawn(recipe({ covers: [] })), "/nowhere/at/all/cover.png")
        tryCompare(failed, "count", 2, 5000, "and the next one is drawn")
    }
    Image { id: file; visible: false; cache: false }
    function test_the_file_is_the_whole_cover_at_its_own_size() {
        const where = StandardPaths.writableLocation(StandardPaths.TempLocation) + "/chilpa-cover-test.png"
        paper.draw(CoverMaker.drawn(recipe({ covers: [] })), where.toString().replace("file://", ""))
        tryCompare(drawn, "count", 1, 5000)
        compare([paper.busy, paper.children.length > 0 && findChild(paper, "coverTitle") === null], [false, true], "and nothing of it stays")
        file.source = where
        tryCompare(file, "status", Image.Ready)
        compare([file.sourceSize.width, file.sourceSize.height], [1024, 1024])
    }
    function test_only_the_layouts_its_covers_are_enough_for_are_offered() {
        const studio = show()
        compare(all(studio, "coverLook").length, 7)
        const pictures = all(studio, "coverPicture")
        mouseClick(pictures[0])
        compare(studio.recipe.covers, ["/b.png", "/c.png"])
        compare(pictures[1].place, 1, "the ones left count from one")
        compare(all(studio, "coverLook").length, 6)
        mouseClick(pictures[1]); mouseClick(pictures[2])
        compare(studio.recipe.covers, ["/c.png"], "the last one stays")
        mouseClick(pictures[0])
        compare(studio.recipe.covers, ["/c.png", "/a.png"], "one put back goes last")
    }
    function test_in_a_short_window_the_buttons_stay_in_sight() {
        const tall = test.height
        test.height = 460
        show()
        const use = findChild(dialog.contentItem, "coverUse"), body = findChild(dialog.contentItem, "coverBody")
        tryVerify(() => body.contentHeight > body.height)
        const spot = use.mapToItem(dialog.contentItem, 0, use.height)
        verify(spot.y <= dialog.height, spot.y + " of " + dialog.height)
        verify(dialog.contentItem.contentHeight <= dialog.contentItem.height + 1, "only what is chosen scrolls")
        dialog.close()
        tryCompare(dialog, "visible", false)
        test.height = tall
    }
    function test_shuffle_and_back_leave_the_title_as_it_is() {
        const studio = show()
        for (let i = 0; i < 25; ++i) mouseClick(findChild(studio, "coverShuffle"))
        compare(studio.recipe.seed, 25)
        compare(studio.past.length, 20)
        const field = findChild(studio, "coverTitleField")
        mouseClick(field)
        keyClick(Qt.Key_End); keyClick(Qt.Key_X)
        compare(studio.recipe.title, "Night Drivex")
        mouseClick(findChild(studio, "coverBack"))
        compare([studio.recipe.seed, studio.recipe.title, studio.past.length], [24, "Night Drivex", 19])
    }
    function test_every_choice_changes_the_cover() {
        const studio = show()
        mouseClick(all(studio, "coverPalette")[1])
        compare(studio.recipe.palette.bg, "#111318")
        mouseClick(all(studio, "coverFace")[2])
        compare(studio.recipe.font, "serif")
        const looks = all(studio, "coverLook")
        looks[looks.length - 1].forceActiveFocus()
        keyClick(Qt.Key_Space)
        compare(studio.recipe.layout, "type")
        findChild(studio, "coverFinish").forceActiveFocus()
        keyClick(Qt.Key_Right)
        compare(studio.recipe.finish, "mono")
        findChild(studio, "coverTitlePlace").forceActiveFocus()
        keyClick(Qt.Key_Left)
        compare(studio.recipe.place, "center")
    }
    function test_it_is_kept_once_and_the_dialog_waits_for_it() {
        const studio = show()
        const use = findChild(studio, "coverUse")
        CoverMaker.folder = "/nowhere/at/all"
        mouseClick(use)
        compare(use.enabled, false)
        tryCompare(studio, "task", "", 5000)
        compare(findChild(studio, "coverNotice").visible, true, "a drawing that could not be written is said")
        compare(CoverMaker.calls[CoverMaker.calls.length - 1], ["discard", CoverMaker.draft()], "and leaves nothing behind")
        studio.task = "keep"
        CoverMaker.kept("/another.png", true)
        compare(kept.count, 0, "what became of another drawing is not its own")
        const shown = Artwork.rev
        CoverMaker.kept(CoverMaker.draft(), false)
        compare(Artwork.rev, shown, "nothing was kept, nothing is read again")
        compare([dialog.visible, use.enabled], [true, true])
        CoverMaker.kept(CoverMaker.draft(), true)
        compare(kept.count, 1)
        compare(Artwork.rev, shown + 1, "whatever shows a record's cover reads it again")
        tryCompare(dialog, "visible", false)
        CoverMaker.kept("/late.png", true)
        compare([Artwork.rev, kept.count], [shown + 2, 1], "also one kept after the dialog closed")
    }
    function test_it_says_whose_covers_they_are_data() {
        return [{ tag: "playlist", text: "Covers in this playlist" }, { tag: "album", text: "Album cover, discs and artist" }, { tag: "collection", text: "Covers in this collection" }]
    }
    function test_it_says_whose_covers_they_are(row) {
        CoverMaker.subject = subject()
        dialog.show(row.tag, 7)
        tryCompare(dialog, "opened", true)
        const studio = findChild(dialog.contentItem, "coverStudio")
        compare(findChild(studio, "coverSource").text, row.text)
        compare(calls("begin")[0], ["begin", row.tag, 7])
        CoverMaker.folder = String(StandardPaths.writableLocation(StandardPaths.TempLocation)).replace("file://", "")
        mouseClick(findChild(studio, "coverUse"))
        tryVerify(() => calls("keep").length === 1)
        compare(calls("keep")[0].slice(0, 3), ["keep", row.tag, 7])
    }
    function test_a_long_read_is_shown_and_one_that_failed_is_said() {
        CoverMaker.subject = null
        dialog.show("collection", 7)
        tryCompare(dialog, "opened", true)
        const studio = findChild(dialog.contentItem, "coverStudio")
        const reading = findChild(studio, "coverReading"), notice = findChild(studio, "coverNotice"), use = findChild(studio, "coverUse")
        tryCompare(reading, "visible", true)
        compare([notice.visible, use.enabled], [false, false])
        CoverMaker.problem = "That collection is gone."
        compare([reading.visible, notice.visible, notice.text, use.enabled], [false, true, "That collection is gone.", false], "and nothing can take the place of its cover")
        CoverMaker.problem = ""
        CoverMaker.document = JSON.stringify(subject())
        compare([reading.visible, notice.visible, use.enabled], [false, false, true])
    }
    function test_the_window_builds_its_dialog_when_it_is_asked_for() {
        const place = findChild(host, "coverMakerPlace")
        compare(place.item, null)
        CoverMaker.subject = subject()
        CoverMaker.request("album", 12)
        tryVerify(() => place.item !== null && place.item.opened)
        compare(calls("begin")[0], ["begin", "album", 12])
        place.item.close()
        tryCompare(place.item, "visible", false)
        mouseClick(under, 550, 380)
        compare(under.clicks, 1, "closed, it takes no click")
        under.forceActiveFocus()
        keyClick(Qt.Key_Escape)
        compare(under.keys, 1, "nor a key")
    }
    function test_closed_nothing_of_it_is_alive() {
        show()
        dialog.close()
        tryCompare(dialog, "visible", false)
        tryVerify(() => findChild(dialog.contentItem, "coverStudio") === null)
        compare(calls("finish").length, 1)
    }
    function test_an_image_of_one_s_own_goes_first_and_is_offered_also_without_covers() {
        const studio = show(subject({ covers: [], recipe: recipe({ covers: [], layout: "type" }) }))
        mouseClick(all(studio, "coverAdd")[0])
        compare(calls("addPicture").length, 1)
        const own = { bg: "#010203", ink: "#ffffff", hot: "#ff0000" }
        CoverMaker.pictureAdded("/mine.png", JSON.stringify([own, dusk]))
        compare([studio.recipe.covers, studio.recipe.layout, studio.pictures], [["/mine.png"], "full", ["/mine.png"]])
        compare(studio.palettes.length, 3, "its colors join, each once")
        compare(studio.palettes[0], own)
        mouseClick(findChild(studio, "coverShuffle")); mouseClick(findChild(studio, "coverBack"))
        compare(studio.pictures, ["/mine.png"])
    }
    function test_a_title_alone_has_designs_and_the_others_none() {
        const studio = show()
        compare(all(studio, "coverDesign").length, 0)
        studio.change({ layout: "type" })
        const designs = all(studio, "coverDesign")
        compare(designs.length, 3)
        compare(designs[0].chosen, true, "the one covers had before there were others")
        designs[2].forceActiveFocus()
        keyClick(Qt.Key_Space)
        compare(studio.recipe.design, "flat")
        compare(all(findChild(studio, "coverPreview"), "coverMark").length, 0)
        studio.change({ layout: "fan" })
        compare(all(studio, "coverDesign").length, 0)
    }
    function test_the_artist_s_picture_joins_when_it_arrives() {
        const studio = show()
        CoverMaker.portrait = "/artist.png"
        compare(studio.pictures.length, 4)
        compare(studio.recipe.covers.length, 3, "offered, not put in")
    }
}
