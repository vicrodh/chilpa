import QtQuick
QtObject {
    property string name: ""
    property string mbid: ""
    property bool label: false
    property bool keptOnly: false
    property bool active: false
    property string source: ""
    property string credit: ""
    property string page: ""
    property string search: ""
    property int looks: 0
    function look() { looks++; search = "looking" }
    function settle() { if (search !== "looking") search = "" }
    property int cancellations: 0
    onActiveChanged: if (!active) { source = ""; credit = ""; page = "" }
    onNameChanged: { source = ""; credit = ""; page = "" }
    function cancel() { cancellations++; source = ""; credit = ""; page = "" }
}
