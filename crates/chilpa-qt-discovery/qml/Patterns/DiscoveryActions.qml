import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

Column {
    id: root
    property string mode: "genres"
    property var selected: ({})
    property var about: ({})
    property var choices: []
    property int tab: 0
    property bool overview: false
    property bool loading: false
    property bool rootTabs: false
    readonly property bool detail: !!selected.kind
    readonly property bool work: selected.kind === "work"
    readonly property bool genre: selected.kind === "genre"
    readonly property bool composer: selected.kind === "composer"
    signal openRequested(var entry)
    signal tabRequested(int tab)
    spacing: Metrics.gap12
    // A composer's page says who it is in its header instead, and a label's is its name.
    Text {
        visible: !root.overview && !root.composer && root.selected.kind !== "label"
        width: parent.width
        text: root.work ? I18n.tr("Available parts, grouped by album and performer. Work tags do not confirm a complete recording.", I18n.rev)
            : root.mode === "genres" ? I18n.tr("Follow a style into its subgenres, or search for one directly.", I18n.rev)
            : root.mode === "labels" ? I18n.tr("The labels that released the albums in your library.", I18n.rev)
            : root.mode === "composers" ? I18n.tr("The people behind the music in your library.", I18n.rev)
            : root.mode === "periods" ? I18n.tr("The composers in your library on a timeline, the newest period first.", I18n.rev)
            : root.mode === "performers" ? I18n.tr("The people who play the classical works in your library, the most recorded first.", I18n.rev)
            : root.mode === "soloists" ? I18n.tr("Soloists credited on the classical works in your library.", I18n.rev)
            : root.mode === "instruments" ? I18n.tr("Classical works under the instruments their titles or their credits say they are for.", I18n.rev)
            : root.mode === "conductors" ? I18n.tr("Conductors credited across your recordings and works.", I18n.rev)
            : root.mode === "ensembles" ? I18n.tr("Orchestras, ensembles, and choirs credited across your library.", I18n.rev)
            : I18n.tr("Works named by work tags or by the titles of their parts, with their composers. Recordings keep their album and performer context.", I18n.rev)
        wrapMode: Text.WordWrap; textFormat: Text.PlainText
        font.pointSize: Type.body; color: Theme.color.textSecondary
    }
    Flow {
        width: parent.width; spacing: Metrics.gap8
        visible: root.work && (root.selected.composers || []).length > 0
        Repeater { model: root.selected.composers || []; PillButton { required property string modelData; text: modelData; maximumWidth: parent.width; onClicked: root.openRequested({kind:"composer",name:modelData}) } }
    }
    Flow {
        objectName: "discoverySubgenres"
        width: parent.width; spacing: Metrics.gap8
        visible: root.genre && !root.overview && root.tab !== 4 && !root.loading
        Repeater { model: (root.about.items || []).slice(0, Metrics.discoveryPreview); PillButton { required property var modelData; text: modelData.name; maximumWidth: parent.width; onClicked: root.openRequested(modelData) } }
    }
    Row {
        visible: root.genre && !root.overview && root.tab !== 4 && (root.about.total || 0) > Metrics.discoveryPreview
        PillButton { text: I18n.tr("All subgenres", I18n.rev); kind: "ghost"; onClicked: { root.tabRequested(4) } }
    }
    Flow {
        width: parent.width
        visible: !!root.selected.recording
        spacing: Metrics.gap8
        PillButton { text: I18n.tr("All recordings", I18n.rev); kind: "ghost"; onClicked: Navigation.goKey("compositions", JSON.stringify(Object.assign({}, root.selected, {recording:"",recordingTitle:"",performer:"",album:0}))) }
        PillButton { objectName: "discoveryRecordingAlbum"; maximumWidth: parent.width; text: root.selected.recordingTitle || ""; visible: (root.selected.album || 0) !== 0; onClicked: Navigation.go("album", root.selected.album) }
        Text { width: Math.min(implicitWidth, parent.width); elide: Text.ElideRight; text: root.selected.performer || ""; textFormat: Text.PlainText; font.pointSize: Type.body; color: Theme.color.textSecondary }
    }
    // Tabs that do not fit are dragged, as a collection's are.
    Flickable {
        id: strip
        objectName: "discoveryTabStrip"
        width: parent.width
        visible: (root.detail && !root.selected.recording) || root.rootTabs
        height: tabs.implicitHeight
        contentWidth: tabs.implicitWidth
        contentHeight: height
        clip: interactive
        interactive: contentWidth > width
        flickableDirection: Flickable.HorizontalFlick
        boundsBehavior: Flickable.StopAtBounds
        // The last tabs are in sight when one of them is the open one.
        function reveal() { contentX = Math.max(0, contentWidth - width) * (root.choices.length > 1 ? root.tab / (root.choices.length - 1) : 0) }
        onWidthChanged: reveal()
        onContentWidthChanged: reveal()
        Connections { target: root; function onTabChanged() { strip.reveal() } }
        SegmentedControl {
            id: tabs
            objectName: "discoveryTabs"
            visible: strip.visible
            options: root.choices.map(text => ({text:text}))
            current: root.tab
            onActivated: index => root.tabRequested(index)
        }
    }
}
