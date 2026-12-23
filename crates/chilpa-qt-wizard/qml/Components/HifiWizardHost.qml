import QtQuick
import app.chilpa.kit
import app.chilpa.wizard
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// Where the window keeps the HiFi Wizard: it listens for the facade asking
// for it, from the menu, a card or a Settings button, and builds the modal
// the first time. From then on the modal follows the facade itself.
Item {
    id: host
    property bool listening: true
    readonly property bool wanted: listening && JSON.parse(HifiWizard.doc || "{}").open === true
    onWantedChanged: if (wanted) place.need()
    Component.onCompleted: if (wanted) place.need()
    Connections {
        target: Prefs
        enabled: host.listening && place.item === null
        function onRevChanged() { HifiWizard.refresh() }
    }
    Deferred { id: place; objectName: "wizardPlace"; sourceComponent: HifiWizardModal {} }
}
