pragma Singleton
import QtQuick
QtObject {
    property bool pending: false
    property string page: ""
    property int selectedId: 0
    property int routeId: 0
    property string routeKey: "radio"
    property string screen: "source"
    property string section: ""
    property int active: 0
    property double visit: 0
    property var tabTitles: []
    property var tabIcons: []
    property int closedIndex: -1
    property int backCount: 0
    property int forwardCount: 0
    property int stepCount: 0
    property var went: []
    // Like the bridge, it goes nowhere without a key.
    function goKey(screen, key) { if (key) went = [screen, key] }
    function go(target, id) { page = target; selectedId = id }
    function creditStops(credit) { return "" }
    function openCredit(credit, index) { went = ["credit", credit, index] }
    function goOrigin(origin) { went = ["origin", origin] }
    property string revealPath: ""
    function openArtist(name) { went = ["artist", name] }
    function openSection(id) { section = id; screen = "settings" }
    function back() { backCount++ }
    function forward() { forwardCount++ }
    function refreshLabels() {}
    function leftBehind(screen, id) { went = ["forgot", screen, id] }
    function step(by) { stepCount += by }
    function close(index) { closedIndex = index }
    function activate(index) { active = index }
}
