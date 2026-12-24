import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.backdrops
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// The wide picture behind the head of a person's page. It is loudest at the
// top right; under the text, on the left, and at its lower edge the page's
// own color covers it, so the words keep the contrast they have without it.
// Nothing is asked for while the page is hidden or the setting is off.
Item {
    id: root
    objectName: "personBackdrop"
    property string name: ""
    property string mbid: ""
    // The page is of the library, whose tags may say who the name is.
    property bool own: false
    property bool shown: visible
    // The dynamic background already fills the window: one or the other.
    readonly property bool wanted: shown && name !== "" && !Theme.ambient && Prefs.rev >= 0 && SettingsModel.kept("integrations.artistBackgrounds") !== "false"
    readonly property bool ready: picture.status === Image.Ready
    readonly property color page: Theme.color.surfaceWindow
    enabled: false
    clip: true

    BackdropModel { id: model; objectName: "backdropModel"; name: root.name; mbid: root.mbid; own: root.own; active: root.wanted }

    // One pixel past each edge: the clip alone ends the picture, as under an
    // album's header.
    Item {
        anchors.fill: parent
        anchors.margins: -1
        opacity: root.ready ? 1 : 0
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: Motion.reduced ? 0 : Motion.networkSlide } }
        Image {
            id: picture
            objectName: "backdropPicture"
            anchors.fill: parent
            source: root.wanted ? model.source : ""
            asynchronous: true
            cache: false
            // Decoded no wider than this: 3.5 MiB at 1280 by 720.
            sourceSize.width: Metrics.backdropDecode
            fillMode: Image.PreserveAspectCrop
            verticalAlignment: Image.AlignTop
        }
        Rectangle {
            anchors.fill: parent
            gradient: Gradient {
                orientation: Gradient.Horizontal
                GradientStop { position: 0.0; color: Qt.alpha(root.page, 0.92) }
                GradientStop { position: 0.55; color: Qt.alpha(root.page, 0.86) }
                GradientStop { position: 1.0; color: Qt.alpha(root.page, 0.35) }
            }
        }
        Rectangle {
            anchors.fill: parent
            gradient: Gradient {
                GradientStop { position: 0.3; color: Qt.alpha(root.page, 0) }
                GradientStop { position: 1.0; color: root.page }
            }
        }
    }
}
