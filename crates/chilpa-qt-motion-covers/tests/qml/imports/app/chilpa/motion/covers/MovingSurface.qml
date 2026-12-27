import QtQuick

// The native item (cxx/moving_surface.cpp) as the tests see it.
Item {
    objectName: "movingSurface"
    property bool filled: false
    signal drawn()
    function show(frame) { filled = frame !== null; if (filled) drawn() }
    function clear() { show(null) }
}
