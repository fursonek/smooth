"""Small, optional JSON-lines helper for Smooth #341. No third-party dependencies."""

import json
import sys


class Island:
    """One complete update. Smooth draws the icon, text and panel."""

    def __init__(self, text: str = "", icon: str = "", *, compact: str = "", ring=None):
        self.text = text
        self.icon = icon
        self.compact = compact
        self.ring = ring
        self.panel = []

    def row(self, title: str, sub: str = "", *, chart=(), id: str = "", url: str = "") -> None:
        if id and url:
            raise ValueError("Choose a click id or a URL")
        if len(self.panel) >= 50:
            raise ValueError("At most 50 panel rows")
        if len(id.encode("utf-8")) > 512:
            raise ValueError("Click id exceeds 512 bytes")
        if url and not url.startswith(("http://", "https://")):
            raise ValueError("Expected an HTTP(S) URL")
        row = {"title": title, "sub": sub}
        if id:
            row["id"] = id
        if url:
            row["url"] = url
        if chart:
            from collections import deque
            row["chart"] = list(deque(chart, maxlen=120))
        self.panel.append(row)

    def _data(self):
        data = {"text": self.text, "icon": self.icon, "panel": self.panel}
        if self.compact:
            data["compact"] = self.compact
        if self.ring is not None:
            data["ring"] = float(self.ring)
        return data

    def send(self) -> None:
        """Write a complete update, also usable directly from event-driven plugins."""
        _write(_encode(self._data()) + b"\n")


def _encode(data):
    return json.dumps(data, ensure_ascii=False, allow_nan=False, separators=(",", ":")).encode("utf-8")


def _write(line):
    if len(line) >= 256 * 1024:
        raise ValueError("Update exceeds the protocol limit")
    sys.stdout.buffer.write(line)
    sys.stdout.buffer.flush()


def snapshot(view) -> None:
    """For refresh_seconds: read one request, reply and return. None means automatic refresh."""
    request = json.loads(sys.stdin.buffer.readline())
    view(request.get("click")).send()


def serve(view, *, on_visibility=None) -> None:
    """Original #341 stream: draw once, then block until the next click or EOF."""
    view(None).send()
    for line in sys.stdin.buffer:
        event = json.loads(line)
        if "click" in event:
            view(event["click"]).send()
        elif "visible" in event and on_visibility is not None:
            on_visibility(event["visible"])


class Group:
    """One process. Smooth requests only the visible islands whose timers have expired."""

    def __init__(self):
        self._views = {}

    def island(self, name: str, *, every: int = 0):
        """The function name becomes the stable local id. Zero means show and clicks only."""
        if type(every) is not int or not 0 <= every <= 86400:
            raise ValueError("every: integer seconds from 0 to 86400")
        if not name.strip() or len(name) > 40 or not name.isprintable():
            raise ValueError("Use a display name of 1–40 printable characters")

        def register(view):
            key = view.__name__
            if not (key.isascii() and key.isidentifier() and key.lower() == key and len(key) <= 32):
                raise ValueError("Use a short lowercase function name, e.g. my_clock")
            if key in self._views or len(self._views) >= 16:
                raise ValueError("Use up to 16 distinct function names")
            self._views[key] = (name, every, view)
            return view
        return register

    def manifest(self):
        """The workshop copies the chosen script as main.py next to this manifest."""
        lines = ['command = ["python.exe", "-B", "-S", "main.py"]']
        for key, (name, every, _) in self._views.items():
            lines.extend(["", "[[islands]]", f'id = "{key}"',
                          "name = " + json.dumps(name, ensure_ascii=False), f"every = {every}"])
        return "\n".join(lines) + "\n"

    def _reply(self, key, click):
        try:
            item = self._views[key][2](click)
            if not isinstance(item, Island):
                raise TypeError("Expected return Island(...)")
            if not all(isinstance(s, str) for s in (item.text, item.icon, item.compact)):
                raise TypeError("Use strings for text, icon and compact")
            return _encode(item._data())
        except Exception as error:
            # Keep the other views alive. Avoid logging the same traceback on each tick.
            item = Island("!", icon="⚠")
            item.row(type(error).__name__, str(error)[:160], id="retry")
            return _encode(item._data())

    def run(self):
        if not self._views:
            raise ValueError("Register at least one @app.island")
        if "--manifest" in sys.argv[1:]:
            _write(self.manifest().encode("utf-8"))
            return
        # Batch simultaneous updates, splitting only when the wire limit requires it.
        # Sequence numbers let the host deliver identical replies after a re-enable.
        seq = 0
        for line in sys.stdin.buffer:
            event = json.loads(line)
            if "click" in event:
                keys = [event["island"]]
            else:
                keys = event["update"]
            chunk = []
            size = 0
            for key in keys:
                if key not in self._views:
                    continue
                prefix = _encode(key) + b":"
                part = prefix + self._reply(key, event.get("click"))
                if len(part) > 256 * 1024 - 128:
                    part = prefix + b'{"text":"Reply too large"}'
                if size + len(part) + 128 >= 256 * 1024:
                    seq += 1
                    self._send(seq, chunk)
                    chunk, size = [], 0
                chunk.append(part)
                size += len(part) + 1
            if chunk:
                seq += 1
                self._send(seq, chunk)

    @staticmethod
    def _send(seq, parts):
        _write(b'{"seq":%d,"updates":{' % seq + b",".join(parts) + b"}}\n")
