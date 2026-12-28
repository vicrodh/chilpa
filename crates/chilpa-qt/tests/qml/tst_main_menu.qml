import QtQuick
import QtTest
import app.chilpa
import app.chilpa.folders
import "qrc:/qt/qml/app/chilpa/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// The main menu's Library: its folders, its servers, and both read again.
TestCase {
    id: test
    name: "MainMenu"
    when: windowShown
    visible: true
    width: 1200; height: 700
    Component { id: factory; TabBar { width: 1100 } }

    function test_updates_and_what_it_updates_have_their_icons() {
        const bar = createTemporaryObject(factory, test)
        const updates = findChild(bar, "mainMenu").entries.find(entry => entry.text === "Updates")
        verify(updates.glyph)
        const [app, plugins] = updates.children
        compare(app.leadingSource.chilpa, true)
        compare(plugins.glyph, Lucide.blocks)
        compare(plugins.family, Lucide.font)
    }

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
