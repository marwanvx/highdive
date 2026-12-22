# The bench fixture app (its title must not start with "Highdive": own windows are blanked from model frames): one form built from spec.json, as a GTK3 window ("gtk") or a web page served on
# localhost ("web"). Every change is written to the state file as
#   {"entries": {id: text}, "checks": {id: bool}, "clicks": {id: n}, "submitted": ..., "log": [..], "ready": true}
# so a task's success check reads what the app itself saw. Every event also changes the status line, so
# the agent's frame comparison always sees a click or a keystroke take effect.
import json
import os
import sys

mode, spec_path, state_path = sys.argv[1:4]
spec = json.load(open(spec_path))
submit_buttons = {w["id"] for w in spec if w.get("submits")}
state = {"entries": {}, "checks": {}, "clicks": {}, "log": [], "ready": False}
for w in spec:
    if w["kind"] == "entry":
        state["entries"][w["id"]] = ""
    elif w["kind"] == "check":
        state["checks"][w["id"]] = bool(w.get("on"))


lock = __import__("threading").Lock()


def save():
    with lock:
        tmp = state_path + ".tmp"
        with open(tmp, "w") as f:
            json.dump(state, f)
        os.replace(tmp, state_path)


def status_text():
    return "last: %s #%d" % (state["log"][-1] if state["log"] else "-", len(state["log"]))


def apply(kind, wid, value=None):
    if kind == "type":
        state["entries"][wid] = value
    elif kind == "check":
        state["checks"][wid] = value
    elif kind == "click":
        state["clicks"][wid] = state["clicks"].get(wid, 0) + 1
        if wid in submit_buttons:
            state["submitted"] = {
                "entries": state["entries"].copy(),
                "checks": state["checks"].copy(),
            }
    state["log"].append("%s:%s" % (kind, wid))
    save()


if mode == "gtk":
    import gi

    gi.require_version("Gtk", "3.0")
    gi.require_version("Gdk", "3.0")
    from gi.repository import GLib, Gdk, Gtk

    css = Gtk.CssProvider()
    css.load_from_data(
        b"window { background: #f4f4f4; } label { font-size: 22px; color: #111111; }"
        b" entry { font-size: 22px; background-image: none; background-color: #ffffff; }"
        b" entry:focus { background-color: #ffe0e0; }"
        b" button { font-size: 22px; background-image: none; background-color: #dddddd; }"
        b" button.flash { background-color: #99ccff; }"
        b" check { min-width: 44px; min-height: 44px; }"
    )
    Gtk.StyleContext.add_provider_for_screen(Gdk.Screen.get_default(), css, Gtk.STYLE_PROVIDER_PRIORITY_USER)
    win = Gtk.Window(title="Bench fixture")
    win.set_decorated(False)
    win.set_default_size(1280, 720)
    win.move(0, 0)
    fixed = Gtk.Fixed()
    win.add(fixed)
    status = Gtk.Label(label=status_text())
    status.set_size_request(1200, 30)
    status.set_xalign(0)
    fixed.put(status, 40, 680)

    def note():
        status.set_text(status_text())

    for w in spec:
        if w["kind"] != "button":
            lab = Gtk.Label(label=w["label"])
            lab.set_xalign(0)
            lab.set_size_request(340, 44)
            fixed.put(lab, w["x"] - 360, w["y"])
        if w["kind"] == "entry":
            e = Gtk.Entry()
            e.set_size_request(w["w"], w["h"])
            e.connect("changed", lambda e, i=w["id"]: (apply("type", i, e.get_text()), note()))
            # A click on an entry that already has the focus must still show: it is an event too.
            e.connect("button-press-event", lambda e, ev, i=w["id"]: (apply("focus", i), note(), False)[-1])
            fixed.put(e, w["x"], w["y"])
        elif w["kind"] == "check":
            c = Gtk.CheckButton()
            c.set_active(bool(w.get("on")))
            c.set_size_request(w["w"], w["h"])
            c.connect("toggled", lambda c, i=w["id"]: (apply("check", i, c.get_active()), note()))
            fixed.put(c, w["x"], w["y"])
        else:
            b = Gtk.Button(label=w["label"])
            b.set_size_request(w["w"], w["h"])

            def clicked(b, i=w["id"]):
                b.get_style_context().add_class("flash") if not b.get_style_context().has_class("flash") else b.get_style_context().remove_class("flash")
                apply("click", i)
                note()

            b.connect("clicked", clicked)
            fixed.put(b, w["x"], w["y"])
    win.connect("destroy", Gtk.main_quit)
    win.show_all()
    win.present()

    def ready():
        # No window manager here: take the keyboard focus the way one would.
        win.get_window().focus(Gdk.CURRENT_TIME)
        state["ready"] = True
        save()
        return False

    GLib.timeout_add(600, ready)
    Gtk.main()
else:
    import html
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

    rows = []
    for w in spec:
        pos = "left:%dpx;top:%dpx;width:%dpx;height:%dpx" % (w["x"], w["y"], w["w"], w["h"])
        if w["kind"] != "button":
            rows.append('<div class="l" style="left:40px;top:%dpx">%s</div>' % (w["y"], html.escape(w["label"])))
        if w["kind"] == "entry":
            rows.append('<input id="%s" style="%s" oninput="ev(\'type\',this.id,this.value)" onmousedown="ev(\'focus\',this.id)">' % (w["id"], pos))
        elif w["kind"] == "check":
            rows.append(
                '<input type="checkbox" id="%s" style="%s" %s onchange="ev(\'check\',this.id,this.checked)">'
                % (w["id"], pos, "checked" if w.get("on") else "")
            )
        else:
            rows.append(
                '<button id="%s" style="%s" onclick="this.classList.toggle(\'flash\');ev(\'click\',this.id)">%s</button>'
                % (w["id"], pos, html.escape(w["label"]))
            )
    page = (
        "<!doctype html><meta charset=utf-8><title>Bench fixture</title><style>"
        "html,body{margin:0;width:1280px;height:720px;overflow:hidden;background:#f4f4f4;font:22px sans-serif;color:#111}"
        ".l{position:absolute;width:340px;height:44px;line-height:44px}"
        "input,button{position:absolute;box-sizing:border-box;font:22px sans-serif;margin:0}"
        "input[type=text],input:not([type]){background:#fff;border:1px solid #888;padding:0 8px}"
        "input:focus{background:#ffe0e0;outline:none}"
        "input[type=checkbox]{width:44px;height:44px}"
        "button{background:#ddd;border:1px solid #888}button.flash{background:#99ccff}"
        "#status{position:absolute;left:40px;top:680px;width:1200px;height:30px}"
        "</style>" + "".join(rows) + '<div id="status">last: - #0</div><script>'
        "var n=0,q=Promise.resolve();/* one at a time: the server handles requests in threads, which could reorder keystrokes */function ev(k,i,v){n++;document.getElementById('status').textContent='last: '+k+':'+i+' #'+n;"
        "q=q.then(function(){return fetch('/event',{method:'POST',body:JSON.stringify({k:k,i:i,v:v})})});}"
        "/* Chrome drops input until it has painted, which a cold start can leave for later than the script */"
        "requestAnimationFrame(function(){requestAnimationFrame(function(){fetch('/ready',{method:'POST'})})});</script>"
    )

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            body = page.encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_POST(self):
            size = int(self.headers.get("Content-Length") or 0)
            body = self.rfile.read(size).decode() if size else ""
            if self.path == "/ready":
                state["ready"] = True
                save()
            elif self.path == "/event":
                e = json.loads(body)
                apply(e["k"], e["i"], e.get("v"))
            self.send_response(204)
            self.end_headers()

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    with open(state_path + ".port", "w") as f:
        f.write(str(server.server_address[1]))
    server.serve_forever()
