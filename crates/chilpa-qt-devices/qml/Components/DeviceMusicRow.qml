import QtQuick
import QtQuick.Controls.Basic as Controls
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// A row of the selections or of the music one opens: a check when it can be
// chosen, else the track's number or the kind's glyph, then its title and what
// it holds. The row is not a Tab stop of its own: its list is, and moves the
// keyboard between rows; the current row opens with Enter and checks with Space.
FocusScope {
    id: row
    property var entry: ({})
    property int rowIndex: 0
    property bool checkable: false
    // What checking does, said to assistive tech and on the check's tip.
    property string checkName
    property bool busy: false
    readonly property bool openable: entry.open === true && !!entry.id
    readonly property bool canCheck: checkable && !!entry.id
    readonly property bool numbered: !checkable && entry.number > 0
    signal toggled(string id)
    signal opened(string id)
    height: DeviceLayout.rowHeight
    // Enter and the press action open; Space and the toggle action check. A row
    // that does only one of the two does it with any of them.
    function activate(check) {
        if (busy) return
        if (openable && !(check && canCheck)) opened(entry.id)
        else if (canCheck) toggled(entry.id)
    }

    ListRowSurface { anchors.fill: parent; rowIndex: row.rowIndex; selected: row.checkable && row.entry.checked === true; hovered: hover.hovered }
    HoverHandler { id: hover; onHoveredChanged: hovered && row.entry.kind === "track" && row.entry.path ? TipState.show(row.entry.path, row) : TipState.hide(row) }
    Component.onDestruction: TipState.hide(row)
    CircleCheck {
        id: check
        objectName: "deviceSelectionCheck"
        visible: row.canCheck
        x: Metrics.gap4
        width: Metrics.button32
        height: parent.height
        // The row says the check and takes its keys; the box shows what the facade holds, so
        // a click asks and does not flip it by itself.
        focusPolicy: Qt.NoFocus
        Accessible.ignored: true
        nextCheckState: () => check.checkState
        checked: row.entry.checked === true
        enabled: !row.busy
        onClicked: row.activate(true)
        HoverHandler { onHoveredChanged: hovered ? TipState.show(row.checkName || row.entry.title || "", check) : TipState.hide(check) }
        Component.onDestruction: TipState.hide(check)
    }
    Icon {
        visible: !row.checkable && !row.numbered
        x: Metrics.gap8
        anchors.verticalCenter: parent.verticalCenter
        glyph: row.entry.kind === "album" ? Icons.disc : row.entry.kind === "artist" ? Icons.user : row.entry.kind === "playlist" ? Icons.playlist : Icons.music
        size: Metrics.iconMd
        color: Theme.color.textSecondary
    }
    Text {
        id: number
        objectName: "deviceTrackNumber"
        visible: row.numbered
        x: Metrics.gap4
        width: Metrics.button32
        anchors.verticalCenter: parent.verticalCenter
        horizontalAlignment: Text.AlignHCenter
        text: row.entry.number > 0 ? String(Math.floor(row.entry.number)) : ""
        textFormat: Text.PlainText
        // A long number shrinks to its column instead of running into the title.
        fontSizeMode: Text.HorizontalFit
        minimumPointSize: Type.micro
        elide: Text.ElideRight
        color: Theme.color.textSecondary
        font.pointSize: Type.section
        font.features: { "tnum": 1 }
    }
    Controls.AbstractButton {
        id: content
        objectName: "deviceMusicOpen"
        focus: true
        x: row.checkable ? check.x + check.width : row.numbered ? number.x + number.width + Metrics.gap8 : Metrics.gap8 + Metrics.iconMd + Metrics.gap8
        width: Math.max(0, parent.width - x - Metrics.gap8)
        height: parent.height
        // A track that neither opens nor checks takes no keys; the row still shows the focus.
        enabled: row.openable || row.canCheck
        // The list is the Tab stop; a click still gives the row the keyboard.
        focusPolicy: Qt.ClickFocus
        Accessible.role: Accessible.ListItem
        Accessible.name: row.entry.title || ""
        Accessible.description: row.canCheck ? row.checkName : ""
        Accessible.checkable: row.canCheck
        Accessible.checked: row.canCheck && row.entry.checked === true
        Accessible.onPressAction: row.activate(false)
        Accessible.onToggleAction: row.activate(true)
        Keys.onPressed: (event) => {
            if (event.key !== Qt.Key_Space && event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter) return
            // A held key is ours too, or the button would press and click on the repeat: check, then open.
            event.accepted = true
            if (!event.isAutoRepeat) row.activate(event.key === Qt.Key_Space)
        }
        background: FocusRing { objectName: "deviceMusicFocusRing"; control: content }
        contentItem: Item {
            Column {
                anchors.verticalCenter: parent.verticalCenter
                width: Math.max(0, parent.width - (arrow.visible ? Metrics.button28 : 0))
                spacing: Metrics.gap4
                Text { width: parent.width; text: row.entry.title || ""; textFormat: Text.PlainText; elide: Text.ElideRight; color: Theme.color.textPrimary; font.pointSize: Type.body; font.weight: Type.medium }
                Text { width: parent.width; text: row.entry.kind === "playlist" ? row.entry.path || row.entry.detail || "" : row.entry.detail || row.entry.path || ""; textFormat: Text.PlainText; elide: Text.ElideRight; color: Theme.color.textSecondary; font.pointSize: Type.small }
            }
            Icon { id: arrow; visible: row.openable; anchors.right: parent.right; anchors.verticalCenter: parent.verticalCenter; glyph: Icons.chevronRight; size: Metrics.iconSm; color: Theme.color.textSecondary }
        }
        HoverHandler { cursorShape: row.openable && !row.busy ? Qt.PointingHandCursor : Qt.ArrowCursor }
        onClicked: row.activate(false)
    }
    FocusRing { objectName: "deviceMusicRowRing"; control: row; visible: row.activeFocus && !content.activeFocus }
}
