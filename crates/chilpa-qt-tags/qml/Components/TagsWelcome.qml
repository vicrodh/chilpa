import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../Theme"

// What a tag is, for who has none.
Column {
    id: welcome
    spacing: Metrics.gap8
    SectionTitle { width: welcome.width; text: I18n.tr("Name your music your way", I18n.rev) }
    Text {
        width: welcome.width
        wrapMode: Text.WordWrap
        text: I18n.tr("A tag is a word you put on tracks or albums, like “For driving”. Combine a few and you get a list that keeps itself up to date.", I18n.rev)
        color: Theme.color.textSecondary
        font.pointSize: Type.bodyLarge
        lineHeight: TagsTheme.leading
    }
}
