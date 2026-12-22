"""Throwaway window for tests/set.rs: every change the app itself sees is printed."""

import gi

gi.require_version("Gtk", "4.0")
from gi.repository import Gtk  # noqa: E402


def say(*what):
    print(*what, flush=True)


def build(app):
    window = Gtk.ApplicationWindow(application=app, title="set-gtk4")
    window.set_default_size(500, 700)
    box = Gtk.Box(orientation=1)
    window.set_child(box)

    def named(widget, label):
        widget.update_property([Gtk.AccessibleProperty.LABEL], [label])
        box.append(widget)
        return widget

    name = named(Gtk.Entry(), "Name")
    name.set_text("old")
    name.connect("changed", lambda e: say("Name", e.get_text()))
    readonly = named(Gtk.Entry(), "Readonly")
    readonly.set_text("fixed")
    readonly.set_editable(False)
    named(Gtk.PasswordEntry(), "Secret").connect("changed", lambda e: say("Secret written"))
    for label, widget in (
        ("Volume", Gtk.Scale.new_with_range(0, 0, 100, 1)),
        ("Count", Gtk.SpinButton.new_with_range(1, 10, 1)),
    ):
        adjustment = widget.get_adjustment()
        named(widget, label)
        adjustment.connect("value-changed", lambda a, k=label: say(k, int(a.get_value())))
    named(Gtk.DropDown.new_from_strings(["Red", "Green", "Blue"]), "Color")
    tabs = Gtk.Notebook()
    for text in ("First", "Second"):
        tabs.append_page(Gtk.Label(label=text + " body"), Gtk.Label(label=text))
    tabs.connect("switch-page", lambda _n, _p, index: say("Tab", index))
    named(tabs, "Tabs")
    scroller = Gtk.ScrolledWindow()
    scroller.set_size_request(400, 120)
    rows = Gtk.ListBox()
    for i in range(60):
        rows.append(Gtk.Button(label=f"item {i}"))
    rows.connect("row-selected", lambda _l, row: row and say("Row", row.get_index()))
    scroller.set_child(rows)
    named(scroller, "Scroller")
    window.present()


app = Gtk.Application()
app.connect("activate", build)
app.run()
