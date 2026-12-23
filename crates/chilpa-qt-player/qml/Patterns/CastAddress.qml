import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// Where a player is, typed by hand: the way in on a network that carries no
// discovery.
Modal {
    id: dialog
    objectName: "castAddress"
    signal given(string address)

    function give() {
        const address = field.text.trim()
        if (address === "") return
        close()
        given(address)
    }
    onAboutToShow: field.text = ""
    onOpened: field.focusInput()

    Column {
        width: parent.width
        spacing: Metrics.gap12

        Text {
            width: parent.width
            text: I18n.tr("Add a BluOS player", I18n.rev)
            textFormat: Text.PlainText
            wrapMode: Text.WordWrap
            font.pointSize: Type.titleSmall
            font.weight: Type.bold
            color: Theme.color.textPrimary
        }
        Text {
            width: parent.width
            text: I18n.tr("Type the player's IP address. Your router and the BluOS app both show it.", I18n.rev)
            textFormat: Text.PlainText
            wrapMode: Text.WordWrap
            font.pointSize: Type.body
            color: Theme.color.textSecondary
        }
        TextField {
            id: field
            objectName: "castAddressField"
            width: parent.width
            placeholder: "192.168.0.20"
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
