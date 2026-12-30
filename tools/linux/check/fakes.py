"""假的托盘宿主和通知服务，把收到的东西记进文件，给 desk.sh 核对用。"""
import sys, dbus, dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib
DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
log = open(sys.argv[1], "a", buffering=1)
W = "org.kde.StatusNotifierWatcher"


class Watcher(dbus.service.Object):
    @dbus.service.method(W, in_signature="s", sender_keyword="who")
    def RegisterStatusNotifierItem(self, item, who=None):
        log.write(f"tray {who if item.startswith('/') else item}\n")

    @dbus.service.method(W, in_signature="s")
    def RegisterStatusNotifierHost(self, _):
        pass

    @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="ss", out_signature="v")
    def Get(self, _, name):
        return {"IsStatusNotifierHostRegistered": True, "ProtocolVersion": dbus.Int32(0)}.get(name, dbus.Array([], signature="s"))

    @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="s", out_signature="a{sv}")
    def GetAll(self, _):
        return {"IsStatusNotifierHostRegistered": True, "ProtocolVersion": dbus.Int32(0)}

    @dbus.service.signal(W)
    def StatusNotifierHostRegistered(self):
        pass


class Notes(dbus.service.Object):
    @dbus.service.method("org.freedesktop.Notifications", in_signature="susssasa{sv}i", out_signature="u")
    def Notify(self, app, _id, _icon, title, body, actions, _hints, _ms):
        log.write(f"note {app} | {title} | {body} | {list(map(str, actions))}\n")
        GLib.timeout_add(4500, lambda: self.ActionInvoked(7, "default"))
        return 7

    @dbus.service.method("org.freedesktop.Notifications", out_signature="as")
    def GetCapabilities(self):
        return ["body", "actions"]

    @dbus.service.method("org.freedesktop.Notifications", in_signature="u")
    def CloseNotification(self, _):
        pass

    @dbus.service.method("org.freedesktop.Notifications", out_signature="ssss")
    def GetServerInformation(self):
        return ("fake", "x", "1", "1.2")

    @dbus.service.signal("org.freedesktop.Notifications", signature="us")
    def ActionInvoked(self, _id, _key):
        pass


names = [dbus.service.BusName(W, bus), dbus.service.BusName("org.freedesktop.Notifications", bus)]
Watcher(bus, "/StatusNotifierWatcher")
Notes(bus, "/org/freedesktop/Notifications")
GLib.MainLoop().run()
