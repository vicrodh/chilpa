import QtQuick
import "../Patterns"

// The listening screen: the history, the recap or the ranking, one entry
// of the window's host for the three. The page is chosen by its own route, the
// way Discovery chooses its mode, so a page on its way out keeps what it
// shows. The recap's scroll is handed up for the host's scroll memory.
Item {
    id: listening
    // The route this page was made for: "active\u001fscreen\u001fid\u001fkey".
    property string page
    property string routeKey
    readonly property string screen: page.split("\u001f")[1] || ""
    readonly property var scrollView: content.item ? (content.item.contentY !== undefined ? content.item : content.item.scrollView || null) : null

    Loader {
        id: content
        anchors.fill: parent
        sourceComponent: listening.screen === "listeningRecap" ? recap : listening.screen === "listeningRanking" ? ranking : history
    }
    Component { id: history; HistoryPage {} }
    Component { id: recap; RecapPage {} }
    Component { id: ranking; RankingPage { routeKey: listening.routeKey } }
}
