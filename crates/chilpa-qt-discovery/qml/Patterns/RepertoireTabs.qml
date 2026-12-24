import QtQuick

// The periods, the performers or the instruments as tabs of `page`, each by its mode. Their
// screen is read from its file when the tab opens: the window does not
// compile it at start (ADR-018), and a tab that was not opened reads nothing.
QtObject {
    id: tabs
    required property Item page
    // What the Gallery shows in place of what is read.
    property var sample: null
    readonly property Component periods: Component { Tab { screen: "Periods" } }
    readonly property Component performers: Component { Tab { screen: "Performers" } }
    readonly property Component instruments: Component { Tab { screen: "Instruments" } }

    component Tab: Loader {
        required property string screen
        readonly property var scrollView: item ? item.scrollView : null
        readonly property bool ready: item !== null && item.ready
        readonly property string error: item ? item.failure : ""
        function retry() { item.ask() }
        Component.onCompleted: setSource("qrc:/qt/qml/app/chilpa/repertoire/qml/Screens/" + screen + "Screen.qml", { scrollbarOverlay: tabs.page, sample: tabs.sample })
    }
}
