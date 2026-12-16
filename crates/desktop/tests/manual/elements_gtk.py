# GTK4 test window for elements.mjs: known layout, moved to a known screen position under Xvfb.
import ctypes, sys
import gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gtk, GLib

X, Y = int(sys.argv[1]), int(sys.argv[2])


def move():
    x11 = ctypes.CDLL("libX11.so.6")
    x11.XOpenDisplay.restype = ctypes.c_void_p
    dpy = x11.XOpenDisplay(None)
    root, parent, n = ctypes.c_ulong(), ctypes.c_ulong(), ctypes.c_uint()
    kids = ctypes.POINTER(ctypes.c_ulong)()
    x11.XQueryTree(ctypes.c_void_p(dpy), x11.XDefaultRootWindow(ctypes.c_void_p(dpy)), ctypes.byref(root), ctypes.byref(parent), ctypes.byref(kids), ctypes.byref(n))
    for i in range(n.value):
        x11.XMoveWindow(ctypes.c_void_p(dpy), kids[i], X, Y)
    x11.XFlush(ctypes.c_void_p(dpy))
    return False


def activate(app):
    win = Gtk.ApplicationWindow(application=app, title="Highdive element test")
    win.set_default_size(400, 300)
    box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
    box.set_margin_top(20)
    box.set_margin_start(20)
    box.append(Gtk.Button(label="Save"))
    box.append(Gtk.LinkButton(uri="https://example.org", label="Docs"))
    entry = Gtk.Entry()
    entry.set_placeholder_text("Search")
    box.append(entry)
    box.append(Gtk.PasswordEntry())
    box.append(Gtk.Label(label="just a label"))
    win.set_child(box)
    win.present()
    GLib.timeout_add(700, move)


app = Gtk.Application(application_id="org.example.highdive_elements")
app.connect("activate", activate)
app.run()
