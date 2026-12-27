import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Components"
import "../Patterns"

// The pieces of collections with made-up ones: a line of the list, a cover,
// the page before there is any, and the questions.
TitledFlow {
    title: "Collections"
    readonly property var road: ({ id: 1, name: "Road", description: "Long ones, for the car", cover: "", covers: [], count: 7, counted: "7 items", visible: true })

    MixtapeLine { width: Metrics.playlistModalWidth; mixtape: parent.road }
    MixtapeLine { width: Metrics.playlistModalWidth; rowIndex: 1; mixtape: ({ name: "Nothing in it", counted: "0 items" }) }
    MixtapeArt {}
    MixtapesEmpty { width: Metrics.playlistModalWidth }
    PillButton { text: "Play next…"; onClicked: menu.show(parent.road, 0, height, { first: true, last: false }) }
    MixtapeMenu { id: menu }
    MixtapeEditor { visible: false }
    MixtapeDeletion { visible: false }
    MixtapesHost {}
}
