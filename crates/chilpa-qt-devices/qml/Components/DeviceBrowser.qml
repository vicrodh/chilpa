import QtQuick
import QtQuick.Controls.Basic as Controls
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// The music a selection or this computer's record holds, flat over the page:
// the trail that led here, Back, the view, a search and the rows 200 at a
// time. The list is one Tab stop; the arrows move and Enter opens.
Item {
    id: panel
    property var document: ({})
    onDocumentChanged: if (search && search.text !== (document.query || "")) search.text = document.query || ""
    property bool busy: false
    // Where the rows came from, as the section names it ("Sync › Queries"); the title follows it.
    property string trail
    readonly property string location: [document.source,document.view,document.artist,document.album,document.page].join("/")
    // Another place starts at the top, on its first row once the model holds the new rows (moved
    // there earlier, the current row would follow an old one).
    property bool restarting: false
    function takeFocus() { list.forceActiveFocus() }
    onLocationChanged: restarting = true
    signal albumAsked(string id)
    signal backAsked()
    signal filterEdited(string text)
    signal pageAsked(int page)
    signal reloadAsked()
    signal viewAsked(string view)

    Column {
        id: head
        width: parent.width
        spacing: Metrics.gap8
        Text {
            objectName: "deviceBrowserTrail"
            width: parent.width
            visible: panel.trail !== ""
            text: [panel.trail, panel.document.title].filter(Boolean).join(" › ")
            textFormat: Text.PlainText
            elide: Text.ElideRight
            font.capitalization: Font.AllUppercase
            font.pointSize: Type.label
            font.weight: Type.semibold
            font.letterSpacing: Type.labelTracking
            color: Theme.color.textSecondary
        }
        Row {
            width: parent.width
            spacing: Metrics.gap8
            BarIconButton { objectName: "deviceBrowserBack"; glyph: Icons.chevronLeft; tip: I18n.tr("Back", I18n.rev); visible: panel.document.can_back === true; enabled: !panel.busy; onClicked: panel.backAsked() }
            Text {
                width: Math.max(0, parent.width - (panel.document.can_back ? Metrics.button28 + Metrics.gap8 : 0) - Metrics.button28 - Metrics.gap8)
                height: Metrics.button28
                verticalAlignment: Text.AlignVCenter
                text: panel.document.album ? panel.document.title + " › " + panel.document.album : panel.document.title || I18n.tr("Music", I18n.rev)
                textFormat: Text.PlainText
                elide: Text.ElideRight
                color: Theme.color.textPrimary
                font.pointSize: Type.body
                font.weight: Type.medium
            }
            BarIconButton { objectName: "deviceBrowserReload"; glyph: Icons.refresh; tip: I18n.tr("Refresh", I18n.rev); enabled: !panel.busy; onClicked: panel.reloadAsked() }
        }
        Text {
            width: parent.width
            visible: text !== ""
            text: panel.document.notice || ""
            textFormat: Text.PlainText
            wrapMode: Text.WordWrap
            maximumLineCount: 2
            elide: Text.ElideRight
            color: Theme.color.textSecondary
            font.pointSize: Type.small
        }
        DeviceNotice { width: parent.width; visible: panel.document.error !== null && panel.document.error !== undefined; error: panel.document.error || null; busy: panel.busy }
        Row {
            width: parent.width
            spacing: Metrics.gap8
            SelectField {
                objectName: "deviceBrowserView"
                width: (parent.width - Metrics.gap8) / 2 // derived: two equal fields and their gap
                options: [I18n.tr("Music", I18n.rev), I18n.tr("Artists", I18n.rev), I18n.tr("Albums", I18n.rev), I18n.tr("Tracks", I18n.rev), I18n.tr("Playlists", I18n.rev)]
                values: ["music", "artists", "albums", "tracks", "playlists"]
                value: panel.document.view || "music"
                enabled: !panel.busy
                onPicked: value => panel.viewAsked(value)
            }
            SearchField {
                id: search
                objectName: "deviceBrowserSearch"
                width: (parent.width - Metrics.gap8) / 2 // derived: two equal fields and their gap
                text: panel.document.query || ""
                placeholder: I18n.tr("Search this view…", I18n.rev)
                enabled: !panel.busy
                onTextChanged: if (text !== (panel.document.query || "")) panel.filterEdited(text)
            }
        }
    }
    KeyedModel { id: music; keyField: "id"; items: panel.document.rows || [] }
    Connections {
        target: music.pending
        function onTriggered() {
            if (!panel.restarting) return
            panel.restarting = false
            list.positionViewAtBeginning()
            list.currentIndex = list.count > 0 ? 0 : -1
        }
    }
    ListView {
        id: list
        objectName: "deviceMusicList"
        Accessible.role: Accessible.List
        Accessible.name: panel.document.album || panel.document.title || I18n.tr("Music", I18n.rev)
        activeFocusOnTab: count > 0
        keyNavigationEnabled: true
        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Home) list.currentIndex = 0
            else if (event.key === Qt.Key_End) list.currentIndex = list.count - 1
            else return
            event.accepted = true
        }
        onCurrentIndexChanged: if (activeFocus) positionViewAtIndex(currentIndex, ListView.Contain)
        y: head.height + Metrics.gap8
        width: Math.max(0, parent.width - Metrics.gap16) // derived: the scrollbar's gutter
        height: Math.max(0, footer.y - y - Metrics.gap4)
        model: music
        clip: true
        reuseItems: true
        cacheBuffer: DeviceLayout.rowHeight * 2 // derived: two adjacent rows
        boundsBehavior: Flickable.StopAtBounds
        Controls.ScrollBar.vertical: ViewportScrollBar { gutter: Metrics.gap4 }
        delegate: DeviceMusicRow {
            required property var model
            required property int index
            width: list.width
            rowIndex: index
            entry: model?.entry || ({})
            busy: panel.busy
            onOpened: id => { list.currentIndex = index; panel.albumAsked(id) }
        }
    }
    DevicePager {
        id: footer
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        page: panel.document.page || 0
        pages: panel.document.pages || 1
        busy: panel.busy
        onPageAsked: page => panel.pageAsked(page)
    }
    Text {
        anchors.centerIn: list
        width: Math.max(0, list.width - Metrics.gap16) // derived: padding on both sides
        visible: (panel.document.rows || []).length === 0 && !panel.document.error
        text: panel.document.loading ? I18n.tr("Loading music…", I18n.rev) : panel.document.query ? I18n.tr("No matching music.", I18n.rev) : panel.document.recorded ? ((panel.document.view && panel.document.view !== "music") || panel.document.album ? I18n.tr("No matching music.", I18n.rev) : I18n.tr("No music has been synced with Chilpa to this storage yet.", I18n.rev)) : I18n.tr("This selection has no tracks.", I18n.rev)
        wrapMode: Text.WordWrap
        horizontalAlignment: Text.AlignHCenter
        color: Theme.color.textSecondary
        font.pointSize: Type.body
    }
    CutTextTips { watching: panel }
}
