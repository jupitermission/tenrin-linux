"""Keep the portal request alive until Files answers it, as an app does."""
import dbus
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
loop = GLib.MainLoop()
portal = bus.get_object("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop")
request = portal.OpenFile("", "Open a file", dbus.Dictionary({}, signature="sv"),
                          dbus_interface="org.freedesktop.portal.FileChooser")


def done(code, results):
    print(int(code), flush=True)
    loop.quit()


bus.add_signal_receiver(done, signal_name="Response",
                        dbus_interface="org.freedesktop.portal.Request", path=request)
loop.run()
