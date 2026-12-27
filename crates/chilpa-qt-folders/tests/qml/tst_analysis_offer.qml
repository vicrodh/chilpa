import QtQuick
import QtTest
import app.chilpa.folders
import "../../qml/Patterns"

// A folder that joins the library asks whether to analyze it too, once
// its scan began, and only when no analysis runs or waits already.
TestCase {
    name: "AnalysisOffer"
    when: windowShown
    visible: true
    width: 900
    height: 700

    AnalysisOffer { id: offer }

    function test_a_new_folder_offers_the_analysis_and_analyze_asks_for_it() {
        LibraryFolders.analyzeAsked = []
        LibraryFolders.added("/music/New")
        tryCompare(offer, "opened", true)
        const buttons = []
        const walk = item => { for (const child of item.children) { if (child.text !== undefined && child.clicked) buttons.push(child); walk(child) } }
        walk(offer.contentItem)
        verify(buttons.some(button => button.text === "Not now"), "the way out says what it is")
        buttons.find(button => button.text === "Analyze").clicked()
        tryCompare(offer, "opened", false)
        compare(LibraryFolders.analyzeAsked, ["/music/New"], "only the folder added")
    }

    function test_not_now_asks_for_nothing() {
        LibraryFolders.analyzeAsked = []
        LibraryFolders.added("/music/New")
        tryCompare(offer, "opened", true)
        keyClick(Qt.Key_Escape)
        tryCompare(offer, "opened", false)
        compare(LibraryFolders.analyzeAsked, [])
    }

    // It waits for its turn, so nothing is left out for being added while
    // another folder is read or analyzed.
    function test_a_folder_added_during_an_analysis_is_offered_too() {
        LibraryFolders.busy = true
        LibraryFolders.added("/m/late")
        tryCompare(offer, "opened", true)
        compare(offer.folder, "/m/late")
        offer.close()
        tryCompare(offer, "opened", false)
        LibraryFolders.busy = false
    }
}
