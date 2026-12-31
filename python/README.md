# Python islands

Open **Settings → Islands → Plugins → Plugins folder** in a build with [plugin support](../README.md#plugins).
Create a folder called `counter`. Copy [smooth_plugin.py](smooth_plugin.py) into it and save the following as `main.py`:

```python
from smooth_plugin import Group, Island

app = Group()
count = 0

@app.island("Counter")
def counter(click):
    global count
    if click == "":
        count += 1
    return Island(str(count), icon="★")

app.run()
```

In that folder run `python -B -S main.py --manifest > plugin.toml` **in Command Prompt** (`cmd.exe`).
This runs the file, so use only code you trust. The generated command expects `python.exe` on PATH.
Reopen settings and choose **Middle** for **Counter**. Click the star to increase the number.

Add up to 16 functions before `app.run()`. Use `@app.island("Clock", every=1)` for a one-second timer.
Regenerate `plugin.toml` after changing names or timers. Turn the entire group off and back on to reload its code.
In-memory state lasts until the process stops.

`click` is `None` for an update, `""` for a click on an island without a panel, or the `id` of a clicked row.
For a panel, use `item.row("Reset", id="reset")` before returning `item`. Leave stdout for the protocol.
For one independent island, `serve(view)` waits for clicks and `snapshot(view)` answers once and exits.
These two use a plain manifest without `[[islands]]`; `snapshot` requires `refresh_seconds`.

Run `python -B -S python/test_plugin.py` from the project root to test the helper.
