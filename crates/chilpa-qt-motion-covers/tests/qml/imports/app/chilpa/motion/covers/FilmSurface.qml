import QtQuick

// The native item (cxx/film_surface.cpp) as the tests see it.
Item {
    property bool filled: false
    property bool exposed: true
    property string card: "/dev/dri/renderD128"
    signal drawn()
    signal refused()
    function show(memory, shape) { filled = true; drawn() }
    function clear() { filled = false }
}
