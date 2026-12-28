import QtQuick
import app.chilpa.kit
import app.chilpa.tags
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Theme"
import "../Components"

// An idea on a line: its covers with Play over them, what it is and what can
// be answered. Without the room for all three beside each other, the answer
// goes under the words.
Item {
    id: row
    property var idea: ({})
    property int visit: 0
    property var result: null
    signal sent(string key)

    readonly property string title: idea.reason === "similar" ? I18n.trArgs("More for {}", [idea.label], I18n.rev) : idea.label || ""
    readonly property string detail: idea.reason === "mood" ? I18n.trCount("{} track from Moods", "{} tracks from Moods", idea.count || 0, I18n.rev)
        : idea.reason === "similar" ? I18n.trCount("{} track that sounds like it", "{} tracks that sound like it", idea.count || 0, I18n.rev)
        : I18n.trCount("{} track you tagged on another album", "{} tracks you tagged on another album", idea.count || 0, I18n.rev)
    readonly property bool narrow: width - TagsTheme.ideaArt - Metrics.gap12 * 2 - answer.implicitWidth < TagsTheme.ideaWords // derived: what the covers and the answer leave

    implicitHeight: narrow ? TagsTheme.ideaRow + answer.height + Metrics.gap8 : TagsTheme.ideaRow

    Item {
        id: art
        objectName: "ideaPlay"
        y: (TagsTheme.ideaRow - height) / 2 // derived: in the middle of the first line
        width: TagsTheme.ideaArt; height: width
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: I18n.tr("Play", I18n.rev) + ", " + row.title
        Accessible.focusable: true
        Accessible.onPressAction: Tags.playIdea(row.visit, row.idea.key)
        Keys.onPressed: event => {
            if (event.key !== Qt.Key_Space && event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter) return
            event.accepted = true
            if (!event.isAutoRepeat) Tags.playIdea(row.visit, row.idea.key)
        }
        CoverCollage { id: covers; anchors.fill: parent; covers: row.idea.covers || [] }
        Rectangle {
            anchors.fill: parent
            radius: covers.radius
            color: play.containsMouse || art.activeFocus || covers.covers.length > 0 ? Theme.color.overlayScrim : Theme.color.fillField
            Icon { anchors.centerIn: parent; glyph: Icons.playerPlayFilled; filled: true; size: Metrics.iconSm; color: covers.covers.length > 0 ? Theme.color.overlayInk : Theme.color.textPrimary }
        }
        FocusRing { control: covers; visible: art.activeFocus }
        MouseArea {
            id: play
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: Tags.playIdea(row.visit, row.idea.key)
            onContainsMouseChanged: containsMouse ? TipState.show(I18n.tr("Play", I18n.rev), art) : TipState.hide(art)
        }
    }
    Column {
        id: words
        anchors { left: art.right; leftMargin: Metrics.gap12; right: row.narrow ? parent.right : answer.left; rightMargin: row.narrow ? 0 : Metrics.gap12 }
        y: (TagsTheme.ideaRow - height) / 2 // derived: in the middle of the first line
        Text {
            objectName: "ideaTitle"
            width: parent.width
            text: row.title; textFormat: Text.PlainText; elide: Text.ElideRight
            color: Theme.color.textPrimary
            font.pointSize: Type.body
            font.weight: Type.semibold
        }
        Text {
            objectName: "ideaDetail"
            width: parent.width
            text: row.detail; wrapMode: Text.WordWrap; maximumLineCount: 2; elide: Text.ElideRight
            color: Theme.color.textSecondary
            font.pointSize: Type.meta
        }
    }
    IdeaAnswer {
        id: answer
        x: row.narrow ? words.x : row.width - width
        y: row.narrow ? TagsTheme.ideaRow : (TagsTheme.ideaRow - height) / 2 // derived: under the words, or in the middle of the line
        idea: row.idea; visit: row.visit; result: row.result
        onSent: key => row.sent(key)
    }
}
