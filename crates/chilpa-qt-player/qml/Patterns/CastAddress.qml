import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// Where a device is, typed by hand: the way in on a network that carries no
// discovery. The kinds come with the menu, one row for all of them.
Modal {
    id: dialog
    objectName: "castAddress"
    signal given(string type, string address)
    property var types: []
    property string type: ""
    readonly property var chosen: types.find(entry => entry.id === type) || null

    function give() {
        const address = field.text.trim()
        if (address === "") return
        close()
        given(type, address)
    }
    onAboutToShow: {
        field.text = ""
        if (!chosen) type = types.length ? types[0].id : ""
    }
    onOpened: field.focusInput()

    Column {
        width: parent.width
        spacing: Metrics.gap12

        Text {
            width: parent.width
            text: I18n.tr("Add a device", I18n.rev)
            textFormat: Text.PlainText
            wrapMode: Text.WordWrap
            font.pointSize: Type.titleSmall
            font.weight: Type.bold
            color: Theme.color.textPrimary
        }
        SelectField {
            objectName: "castAddressType"
            width: parent.width
            options: dialog.types.map(entry => entry.name)
            values: dialog.types.map(entry => entry.id)
            value: dialog.type
            Accessible.name: I18n.tr("Device type", I18n.rev)
            onPicked: (value) => {
                dialog.type = value
                field.focusInput()
            }
        }
        Text {
            width: parent.width
            text: dialog.chosen ? dialog.chosen.hint : ""
            textFormat: Text.PlainText
            wrapMode: Text.WordWrap
            font.pointSize: Type.body
            color: Theme.color.textSecondary
        }
        TextField {
            id: field
            objectName: "castAddressField"
            width: parent.width
            placeholder: dialog.chosen ? dialog.chosen.example : ""
            onAccepted: dialog.give()
        }
        Flow {
            id: buttons
            width: parent.width
            spacing: Metrics.gap8
            layoutDirection: Qt.RightToLeft

            PillButton {
                objectName: "castAddressAdd"
                maximumWidth: buttons.width
                wrapText: true
                kind: "primary"
                text: I18n.tr("Add", I18n.rev)
                enabled: field.text.trim() !== ""
                onClicked: dialog.give()
            }
            PillButton {
                text: I18n.tr("Cancel", I18n.rev)
                onClicked: dialog.close()
            }
        }
    }
}
