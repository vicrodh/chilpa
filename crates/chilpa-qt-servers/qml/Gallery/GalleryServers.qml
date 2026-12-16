import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Patterns"
import "../Components"

TitledFlow {
    title: "Servers"
    PillButton { text: "Delete server music"; onClicked: mediaDelete.open() }
    ServerMediaDeletion { listenForRequests: false }
    ServerMediaDeleteDialog { id: mediaDelete; kind: "album"; localId: 0 }
    ServerKindChoice { width: Metrics.confirmWidth; chosen: "dlna" }
    ServerConnect { width: Metrics.confirmWidth; kind: "dlna"; preview: true
        setup: ({step:"address",kind:"dlna",searching:false,choices:[{id:"http://192.168.0.20:8200/rootDesc.xml",name:"Media server",detail:"MiniDLNA 1.3.3"}]}) }
    ServerFound { width: Metrics.confirmWidth; kind: "jellyfin"; preview: true; chosen: "http://192.168.0.30:8096"
        setup: ({step:"address",searching:false}); found: [{id:"http://192.168.0.30:8096",name:"Jellyfin",detail:"http://192.168.0.30:8096"}] }
    ServerHeaders { width: Metrics.confirmWidth; rows: [{name: "CF-Access-Client-Id", value: "id.access"}] }
    ServerCheck { width: Metrics.confirmWidth; kind: "jellyfin"; connected: true
        setup: ({step:"libraries",label:"Music server",product:"Jellyfin 10.10.7",address:"http://music.local:8096",choices:[{id:"music",name:"Music"}]}) }
    ServerFolders { width: Metrics.confirmWidth; preview: true; chosen: ["albums"]
        setup: ({crumbs:[{id:"0",name:""},{id:"music",name:"Music"}],choices:[{id:"albums",name:"By Album"},{id:"folders",name:"By Folder"}]}) }
    ServerChosen { width: Metrics.confirmWidth; chosen: ["albums"]; names: ({albums: "Music › By Album"}) }
    ServerWizardFooter { width: Metrics.confirmWidth; wizard: ({page: 1, primaryText: "Next", primaryEnabled: true}) }
    ServerQuality { width: Metrics.confirmWidth; preview: true
        setup: ({settings: [{id: "rate", title: "Music bitrate", values: [{id: "r64", title: "64 kbps"}, {id: "r320", title: "320 kbps"}]}]}) }
    ServerPasswordItself { width: Metrics.confirmWidth
        setup: ({step:"password",kind:"subsonic",address:"http://192.168.0.69:4533",passwordThisNetwork:true,networkKnown:false}) }
    ServerLibraries { width: Metrics.confirmWidth; choices: [{id:"music",name:"Music"},{id:"books",name:"Audiobooks"}]; chosen: ["music"] }
    ServerSummary { width: Metrics.confirmWidth; kind: "dlna"; comesIn: ["Music › By Album"]
        setup: ({label:"Media server",product:"MiniDLNA 1.3.3",address:"http://192.168.0.20:8200/rootDesc.xml"}) }
    ServerWizardWords { wizard: ({page: 3, kind: "dlna"}) }
    MusicServers { width: Metrics.settingsMaxWidth; height: Metrics.panesHeight; model: [] }
    ServerTableRow { width: Metrics.settingsMaxWidth; name: "Music server"; status: "Connected"; server: ({icon:"navidrome",product:"Navidrome 0.64.2",tracks:1234}); options:["Edit…","Disable","Sync now","Remove…"]; values:["edit","disable","sync","remove"] }
    ServerWizard { id: serverPreview; preview: ({step:"idle"}) }
    PillButton { text: "Music server modal"; onClicked: serverPreview.open() }
    ServerRemoveDialog { id: removePreview; serverId: 7; message: JSON.stringify({name: "Music server", tracks: 1234, albums: 98, plays: 12})
        preview: ({removing: {id: 7, name: "Music server", state: "removing"}}) }
    PillButton { text: "Removing a music server"; onClicked: removePreview.open() }
}
