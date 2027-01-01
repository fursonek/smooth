"""Probe the real five-band FFT using the isolated output in tests/audio."""
import array
import json
import math
import os
import subprocess
import tempfile
import time

assert os.environ["PIPEWIRE_RUNTIME_DIR"].startswith(os.getcwd() + "/target/audio.")
graph = json.loads(subprocess.check_output(["pw-dump"]))
sinks = [node["info"]["props"]["node.name"] for node in graph
         if node.get("info", {}).get("props", {}).get("media.class") == "Audio/Sink"]
assert "smooth_test" in sinks, sinks
levels = tempfile.TemporaryFile(mode="w+t", dir=os.environ["HOME"])
meter = subprocess.Popen(["target/release/smoothd", "--wave", "smooth_test.monitor"],
                         stdout=levels)
try:
    time.sleep(.65)
    signal = array.array("f")
    for freq in (94, 250, 625, 2000, 5000):
        signal.extend(.12 * math.sin(math.tau * freq * i / 48000) for i in range(24000))
        signal.extend([0.] * 24000)
    subprocess.run(["pw-cat", "--playback", "--raw", "--target=smooth_test", "--rate=48000",
                    "--channels=1", "--format=f32", "-"], input=signal.tobytes(), check=True)
    time.sleep(2.0)
finally:
    meter.terminate()
    meter.wait(timeout=4)
levels.seek(0)
samples = [json.loads(line) for line in levels]
levels.close()
assert samples and all(len(v) == 5 and all(0 <= x <= 1 for x in v) for v in samples)
peaks = [max(v[i] for v in samples) for i in range(5)]
assert min(peaks) > .7, peaks
assert not any(samples[-1]), samples[-1]
print(f"PipeWire monitor PASS, {len(samples)} frames, five peaks", [round(p, 3) for p in peaks])
print("Meter returned to silence.")
