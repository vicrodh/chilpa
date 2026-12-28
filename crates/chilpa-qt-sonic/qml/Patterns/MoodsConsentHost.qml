import QtQuick
import app.chilpa.sonic

// Asks over whichever page Moods was turned on from: its own, Settings or
// Plugins. The window makes one, and the question is built the first time.
Loader {
    id: host
    active: false
    readonly property string question: Moods.question
    function show() {
        if (question === "") { if (item) item.leave(); return }
        active = true
        item.asks = JSON.parse(question)
        item.open()
    }
    onQuestionChanged: show()
    Component.onCompleted: if (question !== "") show()
    sourceComponent: MoodsConsent {
        onAccepted: question => Moods.accept(question)
        onDeclined: question => Moods.decline(question)
    }
}
