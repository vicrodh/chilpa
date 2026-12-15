pragma Singleton
import QtQuick
QtObject {
    property string setup: '{"step":"idle"}'
    property var calls: []
    property int refreshes: 0
    function show(doc) { setup = JSON.stringify(doc) }
    function begin(kind) {
        calls.push(["begin", kind])
        if (kind !== "search" && kind !== "forget" && kind !== "reauth" && !kind.startsWith("choose/")) show({step:"address",kind:kind.startsWith("edit/")?"jellyfin":kind,label:"Saved server",address:"http://music.local",editing:kind.startsWith("edit/")})
    }
    function cancel() { calls.push(["cancel"]); show({step:"idle"}) }
    function address(value) { calls.push(["address",value]) }
    property bool extrasTaken: true
    function extras(away, headers) { calls.push(["extras",away,JSON.parse(headers)]); return extrasTaken }
    function signIn(user, secret, key) { calls.push(["signIn",user,secret,key]) }
    function sendPassword(user, secret, onlyHere) { calls.push(["sendPassword",user,secret,onlyHere]) }
    function finish(value) { calls.push(["finish",JSON.parse(value)]); return true }
    function refresh() { refreshes++ }
    function quickConnect() { calls.push(["quickConnect"]) }
    function pick(id) { calls.push(["pick",id]) }
    function remove(id) { calls.push(["remove",id]); return true }
    function removal(id) { return JSON.stringify({name:"Lab", tracks:12789, albums:826, plays:3, playlists:1, entries:0, touched:0}) }
}
