import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Components"
import "../Patterns"

// The pieces of collections with made-up ones: a line of the list, a cover,
// the page before there is any, and the questions. What is chosen here acts
// on the listener's library, so the sample has an id that none of theirs has.
TitledFlow {
    id: page
    title: "Collections"
    readonly property var road: ({ id: Number.MAX_SAFE_INTEGER, name: "Road", description: "Long ones, for the car", cover: "", covers: [], count: 7, counted: "7 items", visible: true })

    MixtapeLine { width: Metrics.playlistModalWidth; mixtape: page.road }
    MixtapeLine { width: Metrics.playlistModalWidth; rowIndex: 1; mixtape: ({ name: "Nothing in it", counted: "0 items" }) }
    MixtapeArt {}
    MixtapeSidebarRow { width: Metrics.sidebarWidth; name: "Road"; active: true }
    MixtapeBlock { width: Metrics.sidebarWidth }
    MixtapesEmpty { width: Metrics.playlistModalWidth }
    PillButton { text: "Play next…"; onClicked: menu.show(page.road, 0, height, { first: true, last: false }) }
    MixtapeMenu { id: menu }
    MixtapeEditor { visible: false }
    MixtapeDeletion { visible: false }
    MixtapePickerRow { width: Metrics.playlistModalWidth; fresh: true; name: "New collection" }
    MixtapePickerRow { width: Metrics.playlistModalWidth; name: "Road"; detail: "7 items"; holds: true }
    MixtapePicker { visible: false }
    MixtapeExport { visible: false }
    // Named and not made: it would answer, for the window, what any menu asks.
    Component { MixtapesHost {} }
}
