import QtQuick
import app.chilpa.kit
import app.chilpa.gallery

// The pages the other shell crates bring. What is behind a switch is loaded
// only while it is on, here as in the window.
Repeater {
    property var all: GalleryPages.pages()
    readonly property var pages: Array.from(all).filter(page => Prefs.collectionsOn || page.indexOf("/mixtapes/") < 0)
    model: pages
    Loader {
        required property string modelData
        width: parent?.width ?? 0
        source: modelData
    }
}
