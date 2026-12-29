pragma Singleton
import QtQuick

// Generated from Lucide 1.48.0, bot-plus from 1.74.0 (ISC, licenses/lucide-icons.txt).
QtObject {
    readonly property FontLoader iconFont: FontLoader { source: "../../assets/icons/lucide.ttf" }
    readonly property string font: iconFont.name

    readonly property string arrowRight: "\ue049"
    readonly property string audioLines: "\ue55a"
    readonly property string audioLinesOff: "\ue737"
    readonly property string award: "\ue04f"
    readonly property string blocks: "\ue4fa"
    readonly property string bookHeadphones: "\ue547"
    readonly property string bookOpen: "\ue05f"
    readonly property string botMessageSquare: "\ue5ce"
    readonly property string botPlus: "\ue85d"
    readonly property string bug: "\ue20c"
    readonly property string cable: "\ue4e3"
    readonly property string chartColumn: "\ue2a3"
    readonly property string check: "\ue06c"
    readonly property string chevronDown: "\ue06d"
    readonly property string chevronRight: "\ue06f"
    readonly property string circleArrowLeft: "\ue079"
    readonly property string circleArrowRight: "\ue07a"
    readonly property string circleCheckBig: "\ue07c"
    readonly property string circlePause: "\ue07f"
    readonly property string circlePlay: "\ue080"
    readonly property string cloudUpload: "\ue091"
    readonly property string copy: "\ue09e"
    readonly property string database: "\ue0ad"
    readonly property string dices: "\ue2c5"
    readonly property string disc: "\ue0af"
    readonly property string eject: "\ue733"
    readonly property string ellipsis: "\ue0b6"
    readonly property string externalLink: "\ue0b9"
    readonly property string fileUp: "\ue32a"
    readonly property string flagTriangleRight: "\ue238"
    readonly property string folder: "\ue0d7"
    readonly property string glasses: "\ue20d"
    readonly property string importGlyph: "\ue22f"
    readonly property string info: "\ue0f9"
    readonly property string keyboard: "\ue284"
    readonly property string languages: "\ue0fe"
    readonly property string libraryBig: "\ue54e"
    readonly property string link: "\ue102"
    readonly property string listEnd: "\ue2df"
    readonly property string listPlus: "\ue23f"
    readonly property string listStart: "\ue2e1"
    readonly property string listVideo: "\ue2e2"
    readonly property string palette: "\ue1dd"
    readonly property string power: "\ue140"
    readonly property string proportions: "\ue5cf"
    readonly property string radio: "\ue142"
    readonly property string refreshCcwDot: "\ue4b2"
    readonly property string rotateCcw: "\ue148"
    readonly property string rotateCcwClock: "\ue1f5"
    readonly property string route: "\ue53e"
    readonly property string routeOff: "\ue53f"
    readonly property string save: "\ue14d"
    readonly property string searchCode: "\ue4ab"
    readonly property string settings2: "\ue245"
    readonly property string skipBack: "\ue15f"
    readonly property string skipForward: "\ue160"
    readonly property string slidersVertical: "\ue162"
    readonly property string squarePlay: "\ue481"
    readonly property string undo2: "\ue2a1"
    readonly property string userStar: "\ue687"
    readonly property string x: "\ue1b2"
    function imageFallback(name) {
        switch (name) {
        case "user-star": return userStar
        case "disc": return disc
        case "award": return award
        default: return ""
        }
    }
}
