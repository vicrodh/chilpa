import QtQuick
import app.chilpa.kit
import app.chilpa.tags
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// What can be answered to an idea, and what is left once it was: the tracks
// it added and the way back, in the same place.
Row {
    id: answer
    // {key, label, tag, reason, count}.
    property var idea: ({})
    property int visit: 0
    // {state, count} once it was answered; `state` is "busy" meanwhile.
    property var result: null
    // The room it has, and whether turning the idea down is offered elsewhere.
    property real widest: Infinity
    property bool alone: true
    readonly property string state_: result ? result.state : "offered"
    readonly property bool open: state_ === "offered" || state_ === "failed"
    signal sent(string key)

    function send(what) {
        answer.sent(idea.key)
        Tags.answerIdea(visit, idea.key, what)
    }

    spacing: Metrics.gap6
    // The same whatever is in it, so what is under it stays where it is.
    height: Math.max(take.implicitHeight, said.height, back.height)

    PagePill {
        id: take
        objectName: "ideaTake"
        anchors.verticalCenter: parent.verticalCenter
        visible: answer.open || answer.state_ === "busy"
        enabled: answer.open
        // A mood that is no tag is kept as one; a tag there is gets more.
        text: answer.idea.tag ? I18n.trArgs("Add {}", [Number(answer.idea.count).toLocaleString(Qt.locale(), "f", 0)], I18n.rev) : I18n.tr("Keep as tag", I18n.rev)
        subject: answer.idea.label || ""
        wrapText: Number.isFinite(answer.widest)
        maximumWidth: answer.widest - (turn.visible ? turn.width + answer.spacing : 0)
        onClicked: answer.send("take")
    }
    ToolButton {
        id: turn
        objectName: "ideaDismiss"
        visible: answer.alone && take.visible
        enabled: answer.open
        anchors.verticalCenter: parent.verticalCenter
        glyph: Icons.x
        tip: I18n.tr("Not for me", I18n.rev)
        subject: answer.idea.label || ""
        onClicked: answer.send("dismiss")
    }
    Text {
        id: said
        objectName: "ideaSaid"
        width: Math.min(implicitWidth, answer.widest - (back.visible ? back.width + answer.spacing : 0))
        wrapMode: Text.WordWrap; maximumLineCount: 2; elide: Text.ElideRight
        visible: answer.state_ === "taken" || answer.state_ === "refused" || answer.state_ === "gone"
        anchors.verticalCenter: parent.verticalCenter
        text: answer.state_ === "taken" ? I18n.trCount("Added {} track", "Added {} tracks", answer.result.count, I18n.rev)
            : answer.state_ === "refused" ? I18n.tr("Not for me", I18n.rev) : I18n.tr("That tag is gone.", I18n.rev)
        color: Theme.color.textSecondary
        font.pointSize: Type.small
    }
    PagePill {
        id: back
        objectName: "ideaUndo"
        anchors.verticalCenter: parent.verticalCenter
        visible: answer.state_ === "taken" || answer.state_ === "refused"
        kind: "ghost"
        text: I18n.tr("Undo", I18n.rev)
        subject: answer.idea.label || ""
        onClicked: answer.send("undo")
    }
    // Who answers with the keyboard goes on from the same place.
    property bool keyed: false
    onSent: keyed = take.activeFocus || turn.activeFocus || back.activeFocus
    onState_Changed: {
        if (!keyed || state_ === "busy") return
        keyed = false
        // Once the one that takes its place is there.
        Qt.callLater(() => (answer.open ? take : back).forceActiveFocus(Qt.TabFocusReason))
    }
}
