# Replace the bus only. Exercise real GLib argument and response signatures.
class FakeSpotify:
    def call_sync(self, service, path, interface, method, args, reply, flags, timeout, cancel):
        assert service == "org.mpris.MediaPlayer2.spotify"
        assert path == "/org/mpris/MediaPlayer2"
        assert flags == Gio.DBusCallFlags.NO_AUTO_START
        assert interface == (props if method in ("Get", "Set") else player)
        values = args.unpack() if args else ()
        if interface == props:
            assert values[0] == player
        if method == "Get":
            assert args.get_type_string() == "(ss)"
            fields = {
                "Volume": GLib.Variant("d", 0.95),
                "Shuffle": GLib.Variant("b", False),
                "LoopStatus": GLib.Variant("s", "Playlist"),
                "CanSeek": GLib.Variant("b", True),
                "Position": GLib.Variant("x", 7300000),
                "Metadata": GLib.Variant("a{sv}", {
                    "xesam:title": GLib.Variant("s", "Fixture"),
                    "xesam:artist": GLib.Variant("as", ["One", "Two"]),
                    "xesam:url": GLib.Variant("s", "spotify:track:Test42")
                })
            }
            return GLib.Variant("(v)", (fields[values[1]],))
        if method == "Set":
            assert args.get_type_string() == "(ssv)"
            assert args.get_child_value(2).get_variant().get_type_string() == {
                "Volume": "d", "Shuffle": "b", "LoopStatus": "s"}[values[1]]
            values = values[1:]
        elif method == "Seek":
            assert args.get_type_string() == "(x)"
        else:
            assert args is None
        with open("spotify.calls", "a") as log:
            print(json.dumps([method, *values]), file=log)
        return GLib.Variant("()", ())

Gio.bus_get_sync = lambda *args: FakeSpotify()
