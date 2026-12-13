import QtQuick
import QtTest
import app.chilpa
import "../../qml/Screens"

// A record's rows are found by what is typed above them, once the typing
// stops, and a new record starts with nothing typed.
TestCase {
    name: "AlbumTrackSearch"
    when: windowShown
    visible: true
    width: 1200; height: 800

    AlbumScreen { id: screen; width: 1200; height: 800 }

    function test_what_is_typed_reaches_the_rows_and_a_new_record_clears_it() {
        const field = findChild(screen, "albumTrackSearch")
        const rows = findChild(screen, "albumTracks")
        verify(field); verify(rows)
        field.text = "birks"
        tryCompare(rows, "key", "birks")
        field.text = "  birks of  "
        tryCompare(rows, "key", "birks of", 2000, "trimmed once the typing stops")
        screen.albumId = 42
        compare(field.text, "")
        tryCompare(rows, "key", "")
    }
    // The search sits at the right end of the header's buttons, and the
    // record's tags among the header's chips.
    function test_the_header_holds_the_search_and_the_tags() {
        const field = findChild(screen, "albumTrackSearch")
        verify(field.mapToItem(screen, field.width, 0).x > screen.width / 2, "at the right of the buttons")
        compare(findChild(screen, "albumTagLine").parent.parent.objectName, "albumChips")
    }
    // A source's record holds the same search in its own header.
    function test_a_source_record_s_header_holds_the_search() {
        const detail = findChild(screen, "albumChips").parent.parent.detail
        const rows = findChild(screen, "albumTracks")
        detail.selectedId = -5
        let field = null
        tryVerify(() => (field = findChild(screen, "albumTrackSearch")) !== null)
        field.text = "harbour"
        tryCompare(rows, "key", "harbour", 2000)
        detail.selectedId = 0
        tryCompare(rows, "key", "")
    }
}
