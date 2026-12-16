import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The headers a proxy in front of the server asks for, each a name and a
// value; up to 16. The values are typed hidden, as a sign-in is. A row is
// read as it is typed, so adding or taking out one keeps what the others
// hold; the facade checks them all when the address is tried.
Column {
    id: list
    // [{name, value}], as the setup keeps them.
    property var rows: []
    readonly property int most: 16
    spacing: Metrics.gap4

    function add() { list.rows = list.rows.concat([{name: "", value: ""}]) }
    function takeOut(at) {
        const rest = list.rows.slice()
        rest.splice(at, 1)
        list.rows = rest
    }

    Item {
        width: parent.width
        height: addHeader.height
        Text {
            anchors.left: parent.left
            anchors.right: addHeader.left
            anchors.verticalCenter: parent.verticalCenter
            text: I18n.tr("Headers for a proxy (optional)", I18n.rev)
            elide: Text.ElideRight
            font.pointSize: Type.small
            color: Theme.color.textSecondary
        }
        PillButton {
            id: addHeader
            objectName: "serverAddHeader"
            anchors.right: parent.right
            kind: "ghost"
            glyph: Icons.plus
            text: I18n.tr("Add a header", I18n.rev)
            enabled: list.rows.length < list.most
            onClicked: list.add()
        }
    }
    Text {
        visible: list.rows.length > 0
        width: parent.width
        text: I18n.tr("For a proxy that asks for its own key before the server, such as an access token or a cookie. They go with every request to this server and are kept as safely as its sign-in.", I18n.rev)
        wrapMode: Text.WordWrap
        font.pointSize: Type.small
        color: Theme.color.textTertiary
    }
    Repeater {
        model: list.rows.length
        Row {
            id: row
            required property int index
            width: list.width
            spacing: Metrics.gap6
            TextField {
                objectName: "serverHeaderName_" + row.index
                width: (row.width - takeOut.width - row.spacing * 2) * 2 / 5 // derived: the name takes two fifths
                anchors.verticalCenter: parent.verticalCenter
                text: list.rows[row.index].name
                placeholder: I18n.tr("Name", I18n.rev)
                onTextEdited: list.rows[row.index].name = text
            }
            TextField {
                objectName: "serverHeaderValue_" + row.index
                width: (row.width - takeOut.width - row.spacing * 2) * 3 / 5 // derived: the value takes three fifths
                anchors.verticalCenter: parent.verticalCenter
                text: list.rows[row.index].value
                secret: true
                placeholder: I18n.tr("Value", I18n.rev)
                onTextEdited: list.rows[row.index].value = text
            }
            IconButton {
                id: takeOut
                objectName: "serverTakeOutHeader_" + row.index
                anchors.verticalCenter: parent.verticalCenter
                size: Metrics.button24
                glyph: Icons.x
                tip: I18n.tr("Take it out", I18n.rev)
                onClicked: list.takeOut(row.index)
            }
        }
    }
}
