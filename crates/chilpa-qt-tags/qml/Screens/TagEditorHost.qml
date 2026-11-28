import QtQuick
import app.chilpa.tags
import "../Patterns"

// The one tag editor: the menus only ask for it (`Tags.edit`), and it opens
// over whatever screen is showing.
Item {
    TagEditor { id: editor }
    Connections {
        target: Tags
        function onEditRequested(kind, ids, focus) { editor.show(kind, ids, focus) }
    }
}
