import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// Where a file on the player came from, in small capitals, as the facade
// words it: nothing for this Chilpa's music, "From other Chilpa instance" or
// "Not from Chilpa".
Text {
    property string tag
    objectName: "deviceOriginTag"
    visible: tag !== ""
    text: tag
    textFormat: Text.PlainText
    elide: Text.ElideRight
    font.capitalization: Font.AllUppercase
    font.pointSize: Type.micro
    font.weight: Type.semibold
    font.letterSpacing: Type.labelTracking
    color: Theme.color.textSecondary
}
