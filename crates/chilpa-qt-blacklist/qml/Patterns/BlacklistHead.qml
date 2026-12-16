import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"
import "../Components"

// The manager's head, as QBZ draws it (views/BlacklistManagerView.qml,
// chromeCol): the closed eye and the title, the three tabs, what the tab
// hides, then the row of controls (the switch, the search, Clear All and,
// at the right, how many the tab holds) and, while the hiding is off, the
// amber notice. 14 between each.
Column {
    id: head
    property int tab: 0
    property string query: ""
    // Whether the hiding is on.
    property bool filtering: true
    // How many the tab holds, whatever the search.
    property int count: 0
    signal tabChosen(int tab)
    signal searched(string query)
    signal switched(bool on)
    signal clearRequested()
    spacing: Metrics.gap14

    Row {
        spacing: Metrics.gap12
        Icon {
            anchors.verticalCenter: parent.verticalCenter
            glyph: SourceGlyphs.blindEye
            iconFamily: SourceGlyphs.font
            size: BlacklistTheme.heading
            color: Theme.color.textTertiary
        }
        Text {
            anchors.verticalCenter: parent.verticalCenter
            text: I18n.tr("Blacklist", I18n.rev)
            textFormat: Text.PlainText
            font.pointSize: Type.heroTitle
            font.weight: Type.bold
            color: Theme.color.textPrimary
        }
    }
    SegmentedControl {
        objectName: "blacklistTabs"
        options: [{ text: I18n.tr("Artists", I18n.rev) }, { text: I18n.tr("Albums", I18n.rev) }, { text: I18n.tr("Genres", I18n.rev) }]
        current: head.tab
        onActivated: (index) => head.tabChosen(index)
    }
    Text {
        width: parent.width
        text: head.tab === 0 ? I18n.tr("Blacklisted artists are hidden from search results, radio, suggestions, and similar artists.", I18n.rev)
            : head.tab === 1 ? I18n.tr("Blocked albums are hidden from search, discovery, and listings — even when their artist is allowed.", I18n.rev)
            : I18n.tr("Blocked genres are hidden from search, discovery, and listings — along with their subgenres.", I18n.rev)
        textFormat: Text.PlainText
        wrapMode: Text.WordWrap
        font.pointSize: Type.reading
        color: Theme.color.textTertiary
    }
    Item {
        width: parent.width
        height: BlacklistTheme.controls
        Row {
            anchors.verticalCenter: parent.verticalCenter
            spacing: Metrics.gap12
            BlacklistChip {
                objectName: "blacklistSwitch"
                glyph: head.filtering ? Icons.eye : Icons.eyeOff
                text: head.filtering ? I18n.tr("Enabled", I18n.rev) : I18n.tr("Disabled", I18n.rev)
                tint: head.filtering ? Theme.color.accent : Theme.color.textTertiary
                ink: tint
                onClicked: head.switched(!head.filtering)
            }
            SearchField {
                id: field
                objectName: "blacklistSearch"
                anchors.verticalCenter: parent.verticalCenter
                width: BlacklistTheme.field
                height: BlacklistTheme.controls
                placeholder: ""
                Component.onCompleted: text = head.query
                onTextChanged: head.searched(text)
                onEscaped: text = ""
            }
            BlacklistChip {
                objectName: "blacklistClear"
                visible: head.count > 0
                glyph: Icons.trash
                glyphSize: BlacklistTheme.clearGlyph
                text: I18n.tr("Clear All", I18n.rev)
                tint: Theme.color.favorite
                ink: Theme.color.statusNegative
                danger: true
                onClicked: head.clearRequested()
            }
        }
        Text {
            objectName: "blacklistCount"
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            text: head.tab === 0 ? I18n.trCount("{} artist", "{} artists", head.count, I18n.rev)
                : head.tab === 1 ? I18n.trCount("{} album", "{} albums", head.count, I18n.rev)
                : I18n.trCount("{} genre", "{} genres", head.count, I18n.rev)
            textFormat: Text.PlainText
            font.pointSize: Type.body
            color: Theme.color.textTertiary
        }
    }
    BlacklistBanner {
        objectName: "blacklistNotice"
        width: parent.width
        kind: "notice"
        visible: !head.filtering
    }
}
