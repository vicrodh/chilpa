import QtQuick
import QtTest
import app.chilpa
import app.chilpa.folders
import "qrc:/qt/qml/app/chilpa/qml/Patterns"

// The main menu's Library: its folders, its servers, and both read again.
TestCase {
    id: test
    name: "MainMenu"
    when: windowShown
    visible: true
    width: 1200; height: 700
    Component { id: factory; TabBar { width: 1100 } }

    function test_library_opens_folders_and_servers_and_reads_both_again() {
        const bar = createTemporaryObject(factory, test)
        const menu = findChild(bar, "mainMenu")
        const library = menu.entries.find(entry => entry.text === "Library")
        compare(library.submenu, true)
        compare(library.children.map(entry => entry.text), ["Folders", "Self-hosted servers", "Resync everything"])
        const choose = index => menu.actionChosen(library.children[index])
        choose(0)
        compare(Navigation.page, "libraryFolders")
        choose(1)
        compare(Navigation.screen, "settings")
        compare(Navigation.section, "sources")
        const before = LibraryFolders.resyncs
        Navigation.page = ""
        choose(2)
        compare(LibraryFolders.resyncs, before + 1)
        compare(Navigation.page, "libraryFolders", "where the scan shows how it goes")
    }
}
