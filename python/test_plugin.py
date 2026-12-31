import json
from pathlib import Path
import subprocess
import sys
import unittest

from smooth_plugin import Group, Island


class PluginTests(unittest.TestCase):
    def run_plugin(self, mode, data):
        code = f'''
from smooth_plugin import Island, {mode}
def view(click):
    island = Island("Старт" if click is None else "ID:" + click, "★", compact="OK", ring=0.0)
    island.row("Детали", id="page", chart=[0.4])
    return island
{mode}(view)
'''
        result = subprocess.run([sys.executable, "-B", "-S", "-c", code],
                                cwd=Path(__file__).parent, input=data.encode(), capture_output=True,
                                check=True, timeout=10)
        return [json.loads(line) for line in result.stdout.splitlines()]

    def test_snapshot(self):
        first, = self.run_plugin("snapshot", "{}\n")
        self.assertEqual(first["text"], "Старт")
        self.assertEqual(first["ring"], 0.0)
        self.assertEqual(first["compact"], "OK")
        self.assertEqual(first["panel"][0]["chart"], [0.4])
        clicked, = self.run_plugin("snapshot", '{"click":"page"}\n')
        self.assertEqual(clicked["text"], "ID:page")

    def test_stream(self):
        rows = self.run_plugin("serve", '{"visible":false}\n{"visible":true}\n{"click":""}\n{"click":"проверка"}\n')
        self.assertEqual([row["text"] for row in rows], ["Старт", "ID:", "ID:проверка"])

    def test_visibility(self):
        code = 'from smooth_plugin import Island, serve; serve(lambda _: Island("ok"), on_visibility=lambda shown: Island(str(shown)).send())'
        result = subprocess.run([sys.executable, "-B", "-S", "-c", code], cwd=Path(__file__).parent,
                                input=b'{"visible":false}\n{"visible":true}\n', capture_output=True, check=True, timeout=10)
        self.assertEqual([json.loads(row)["text"] for row in result.stdout.splitlines()], ["ok", "False", "True"])

    def test_rows(self):
        island = Island()
        with self.assertRaises(ValueError):
            island.row("x", id="x", url="https://example.org")
        with self.assertRaises(ValueError):
            island.row("x", url="file:///a")
        island.row("x", chart=[0.1] * 130 + [0.8])
        self.assertEqual(len(island.panel[0]["chart"]), 120)
        self.assertEqual(island.panel[0]["chart"][-1], 0.8)

    def test_shared_clicks_and_state(self):
        events = [{"update": ["counter", "clock"]}, {"island": "counter", "click": "plus"},
                  {"update": ["clock"]}, {"island": "counter", "click": "plus"},
                  {"island": "counter", "click": "zero"}]
        code = """
from smooth_plugin import Group, Island
app = Group()
count = 0
@app.island("Counter")
def counter(click):
    global count
    if click == "plus":
        count += 1
    if click == "zero":
        count = 0
    return Island(str(count))
@app.island("Clock", every=1)
def clock(click):
    return Island("12:00")
app.run()
"""
        result = subprocess.run([sys.executable, "-B", "-S", "-c", code], cwd=Path(__file__).parent,
                                input="".join(json.dumps(e) + "\n" for e in events).encode(),
                                capture_output=True, check=True, timeout=10)
        replies = [json.loads(line)["updates"] for line in result.stdout.splitlines()]
        self.assertEqual(set(replies[0]), {"clock", "counter"})
        self.assertEqual(list(replies[1]), ["counter"])
        self.assertEqual(list(replies[2]), ["clock"])
        self.assertEqual([r["counter"]["text"] for r in replies if "counter" in r], ["0", "1", "2", "0"])

    def test_failed_view_leaves_neighbour_alive(self):
        code = """
from smooth_plugin import Group, Island
app = Group()
@app.island("Bad")
def broken(click):
    raise ValueError("test")
@app.island("OK")
def good(click):
    return Island("OK")
app.run()
"""
        result = subprocess.run([sys.executable, "-B", "-S", "-c", code], cwd=Path(__file__).parent,
                                input=b'{"update":["broken","good"]}\n{"update":["good"]}\n',
                                capture_output=True, check=True, timeout=10)
        first, second = [json.loads(line)["updates"] for line in result.stdout.splitlines()]
        self.assertEqual(first["broken"]["panel"][0]["title"], "ValueError")
        self.assertEqual(first["good"]["text"], "OK")
        self.assertEqual(second["good"]["text"], "OK")

    def test_manifest_validation(self):
        app = Group()
        def view(click):
            return Island("ok")
        app.island("Clock")(view)
        with self.assertRaises(ValueError):
            app.island("Duplicate")(view)
        with self.assertRaises(ValueError):
            app.island("Fast", every=0.1)


if __name__ == "__main__":
    unittest.main()
