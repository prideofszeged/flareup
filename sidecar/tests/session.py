# A short fail-safe prevents leaks if a test assertion interrupts the stop path.
import signal
signal.alarm(20)


class Reply:
    def unpack(self):
        return (True,)


class Gio:
    BusType = DBusCallFlags = type('Enum', (), dict(SESSION=0, NONE=0))

    def bus_get_sync(*args):
        return Gio()

    def call_sync(self, *args):
        if args[3] == 'Inhibit':
            with open('inhibitions', 'a') as log:
                print(os.getpid(), args[4][-1], file=log)
        return Reply()

    def is_closed(self):
        return False


class GLib:
    VariantType = type('VariantType', (), dict(new=str))

    def Variant(sig, v):
        return v
