// Only talk to Spotify. Never fall back to the first available media player.
export const mpris = String.raw`
import json, sys
from gi.repository import GLib, Gio
player = "org.mpris.MediaPlayer2.Player"
props = "org.freedesktop.DBus.Properties"
command = sys.argv[1]

def call(interface, method, args=None):
    return bus.call_sync("org.mpris.MediaPlayer2.spotify", "/org/mpris/MediaPlayer2",
        interface, method, args, None, Gio.DBusCallFlags.NO_AUTO_START, 2500, None).unpack()

def get(key):
    return call(props, "Get", GLib.Variant("(ss)", (player, key)))[0]

def put(key, kind, value):
    call(props, "Set", GLib.Variant("(ssv)", (player, key, GLib.Variant(kind, value))))

def run():
    actions = {"togglePlayPause":"PlayPause", "next":"Next", "previous":"Previous"}
    if command in actions:
        call(player, actions[command])
        return {"message": {"next":"Next track","previous":"Previous track","togglePlayPause":"Toggled playback"}[command]}
    if command.startswith("volume"):
        suffix = command[6:]
        if suffix in ("Up","Down"):
            level = round(get("Volume") * 100) + (10 if suffix == "Up" else -10)
            level = max(0, min(100, level))
        else:
            level = int(suffix)
        put("Volume","d",level/100)
        return {"message":f"Volume set to {level}%"}
    if command == "toggleShuffle":
        enabled = not get("Shuffle")
        put("Shuffle","b",enabled)
        return {"message":"Shuffle on" if enabled else "Shuffle off"}
    if command == "cycleRepeat":
        mode = {"None":"Playlist","Playlist":"Track","Track":"None"}[get("LoopStatus")]
        put("LoopStatus","s",mode)
        return {"message":"Repeat " + mode.lower()}
    if command in ("skip15","back15","replay"):
        if not get("CanSeek"):
            return {"error":"Spotify cannot seek in this track"}
        offset = -get("Position") if command == "replay" else (15000000 if command == "skip15" else -15000000)
        call(player,"Seek",GLib.Variant("(x)",(offset,)))
        return {"message":{"skip15":"Skipped ahead 15 seconds","back15":"Back 15 seconds","replay":"Replaying"}[command]}
    meta = get("Metadata")
    if not meta.get("xesam:title"):
        return {"error":"Nothing is currently playing in Spotify"}
    return {"title":meta["xesam:title"],"artist":", ".join(meta.get("xesam:artist",[])),
            "url":meta.get("xesam:url","")}

try:
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    print(json.dumps(run()))
except GLib.Error as e:
    code = Gio.DBusError.get_remote_error(e) or ""
    if code.endswith(("ServiceUnknown","NameHasNoOwner")) or "bus" not in globals():
        print(json.dumps({"error":"Open Spotify Desktop in your Linux session first"}))
    else:
        print(json.dumps({"error":"Spotify could not perform this action on the active device"}))
`;
