import QtQuick
import QtTest
import app.chilpa.mini
import "../../qml/Screens"

// Closed to the tray, the mini player goes and comes back as itself; where
// a close quits, it gives the window back first.
TestCase {
    id: test
    name: "MiniTray"
    when: windowShown
    visible: true
    width: 200; height: 100

    property int closes: 0
    Window { id: full; width: 300; height: 200; visible: false; onClosing: (close) => { test.closes += 1; close.accepted = false } }
    QtObject {
        id: driving
        property bool miniOpen: false
        property bool tray: true
        signal miniAsked()
        signal presentMini()
        signal quitMini()
        function staysInTray() { return tray }
        function restorePlace() {}
    }
    MiniHost { id: host; window: full; controls: driving; hooked: false }

    function init() {
        test.closes = 0
        Mini.open = false
        full.show()
        Mini.enter()
        tryVerify(() => host.mini && host.mini.visible)
        verify(!full.visible)
    }
    function cleanup() { Mini.open = false; full.hide() }

    function test_to_the_tray_and_back_as_the_mini_player() {
        driving.tray = true
        Mini.closeApp()
        verify(!host.mini.visible)
        verify(!full.visible, "the window does not come back in its place")
        verify(Mini.open)
        compare(test.closes, 0)
        driving.presentMini()
        verify(host.mini.visible)
        verify(!full.visible)
        driving.miniAsked()
        verify(full.visible, "the way back to the window")
        verify(!host.mini.visible)
    }
    function test_a_close_that_quits_closes_the_window() {
        driving.tray = false
        Mini.closeApp()
        verify(!Mini.open)
        compare(test.closes, 1)
    }
}
