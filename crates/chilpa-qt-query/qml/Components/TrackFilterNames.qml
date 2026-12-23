import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/FilterNames.js" as FilterNames

// The checklist's display names over FilterNames.js, with the source names it has seen.
QtObject {
    property var sourceNames: ({})
    function label(field) { return FilterNames.label(field, I18n) }
    function value(field, key, label) { return FilterNames.value(field, key, label, sourceNames, I18n) }
    function selectedSources(current, selected) { return FilterNames.selectedSources(current, selected) }
    function rememberSources(current, selected, items) { return FilterNames.rememberSources(current, selected, items) }
    function summary(field, selected) { return FilterNames.summary(field, selected, sourceNames, I18n) }
}
