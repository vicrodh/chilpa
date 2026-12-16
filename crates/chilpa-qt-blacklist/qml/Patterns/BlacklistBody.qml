import QtQuick
import QtQuick.Controls.Basic
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"
import "../Components"

// The manager's body, in one of four states as QBZ has them
// (views/BlacklistManagerView.qml, bodyBranch): 1 reading, 2 the tab is
// empty, 3 nothing matches the search, 4 the rows. A row taken off leaves
// at once and comes back if the blacklist says it stayed.
Item {
    id: body
    property int branch: 1
    property int tab: 0
    property string query: ""
    property var rows: []
    // Where the scrollbar draws, in the page's margin.
    property Item scrollbarOverlay: null
    readonly property string arm: ["artist", "album", "genre"][tab] || "artist"
    readonly property alias list: view
    // The rows taken off and not read again yet, by "kind:key".
    property var gone: ({})
    signal selectRequested(string kind, string key)
    signal removeRequested(string kind, string key)

    // A row the blacklist kept comes back; one it let go stays away until
    // the rows are read again.
    function settled(what, hidden) {
        if (!hidden || !(what in gone)) return
        const next = Object.assign({}, gone)
        delete next[what]
        gone = next
    }
    onRowsChanged: gone = ({})

    Column {
        objectName: "blacklistLoading"
        visible: body.branch === 1
        anchors.centerIn: parent
        spacing: 0
        BusyMark {
            anchors.horizontalCenter: parent.horizontalCenter
            clock: Pulse
            active: body.branch === 1
            size: BlacklistTheme.spinner
            color: Theme.color.textTertiary
        }
        Text {
            anchors.horizontalCenter: parent.horizontalCenter
            text: I18n.tr("Loading blacklist…", I18n.rev)
            textFormat: Text.PlainText
            font.pointSize: Type.reading
            color: Theme.color.textTertiary
        }
    }
    BlacklistEmpty {
        objectName: "blacklistEmpty"
        visible: body.branch === 2
        anchors.centerIn: parent
        glyph: SourceGlyphs.blindEye
        glyphFamily: SourceGlyphs.font
        title: body.tab === 0 ? I18n.tr("No blacklisted artists", I18n.rev)
            : body.tab === 1 ? I18n.tr("No blocked albums", I18n.rev)
            : I18n.tr("No blocked genres", I18n.rev)
        detail: body.tab === 0 ? I18n.tr("To hide an artist, go to their page and use the menu.", I18n.rev)
            : body.tab === 1 ? I18n.tr("To block an album, open its menu and choose Block this album.", I18n.rev)
            : I18n.tr("To block a genre, open its menu and choose Block this genre.", I18n.rev)
    }
    BlacklistEmpty {
        objectName: "blacklistNoResults"
        visible: body.branch === 3
        anchors.centerIn: parent
        glyph: Icons.search
        title: I18n.trArgs("No results for \"{}\"", [body.query], I18n.rev)
    }
    ListView {
        id: view
        objectName: "blacklistRows"
        visible: body.branch === 4
        anchors.fill: parent
        model: body.branch === 4 ? body.rows : []
        spacing: Metrics.gap4
        clip: true
        cacheBuffer: BlacklistTheme.row * 2 // derived: two rows past the viewport
        boundsBehavior: Flickable.StopAtBounds
        // In the middle of the page's margin to its right, off the rows.
        ScrollBar.vertical: ViewportScrollBar { gutter: Metrics.pageGutter; overlayParent: body.scrollbarOverlay }
        delegate: BlacklistRow {
            required property var modelData
            readonly property bool away: (body.arm + ":" + modelData.key) in body.gone
            width: ListView.view.width
            height: away ? 0 : BlacklistTheme.row
            visible: !away
            arm: body.arm
            row: modelData
            onSelectRequested: body.selectRequested(body.arm, modelData.key)
            onRemoveRequested: {
                body.gone = Object.assign({ [body.arm + ":" + modelData.key]: true }, body.gone)
                body.removeRequested(body.arm, modelData.key)
            }
        }
    }
}
