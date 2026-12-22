pragma Singleton
import QtQuick
QtObject {
    property var verdicts: ({})
    property int asked: 0
    function playlists(tracks) { ++asked; return JSON.stringify(verdicts) }
}
