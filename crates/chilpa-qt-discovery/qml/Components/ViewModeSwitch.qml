import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// Grid / Sidebar view toggle shared by Labels, Composers and Artists screens.
SegmentedControl {
    id: switcher
    property string viewMode: "grid"
    signal modeChosen(string next)
    options: [
        { glyph: Icons.layoutGrid, tip: I18n.tr("Grid view", I18n.rev) },
        { glyph: Icons.layoutSidebarLeftExpand, tip: I18n.tr("Sidebar view", I18n.rev) }
    ]
    current: viewMode === "sidebar" ? 1 : 0
    onActivated: index => switcher.modeChosen(index === 1 ? "sidebar" : "grid")
}
