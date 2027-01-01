# Keep Gio variants and the GLib loop real. No desktop access during tests.
class FakeBus:
    def signal_subscribe(self, service, interface, signal, *args):
        assert interface == "org.freedesktop.portal.Request" and signal == "Response"
        self.respond = args[-2]
        return 1

    def signal_unsubscribe(self, sub):
        assert sub == 1

    def call_sync(self, service, path, interface, method, params, *args):
        assert interface == "org.freedesktop.portal.Screenshot" and method == "PickColor"
        assert params.unpack() == ("", {})
        handle = "/test/request"
        response = GLib.Variant("(ua{sv})", (STATUS, {"color": GLib.Variant("(ddd)", (1., .5, 0.))}))
        GLib.idle_add(self.respond, None, service, handle, None, None, response)
        return GLib.Variant("(o)", (handle,))

Gio.bus_get_sync = lambda *args: FakeBus()
