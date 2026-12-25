# CPU temperature helper

Smooth does not ask for administrator rights. Some machines still hide the CPU package temperature behind a vendor driver, a vendor WMI class, or another sensor that only an elevated program can read.

On those machines a small helper can do the elevated read, and Smooth can stay a normal user program.

## What Smooth reads

Path: `%LOCALAPPDATA%\Smooth\cpu-temp.txt`

```text
cpu_temp=75.0
unix_ms=1735150000123
```

- `cpu_temp` is degrees Celsius.
- `unix_ms` is the Unix time of that reading, in milliseconds.
- A value outside 1–124 is ignored.
- A timestamp older than 5 seconds is ignored.

Write a temporary file first, then replace `cpu-temp.txt`, so Smooth never reads a half-written file.

If the file is missing or stale, the Processor island keeps the usage number and leaves the temperature empty.

## How to make one

1. Find a sensor that answers on that machine. Common places are the vendor WMI namespace `root\WMI`, the vendor control app, or a hardware library that already knows that OEM.
2. Check whether an ordinary user can read it. If Windows returns access denied, the helper has to run elevated.
3. Poll about once a second and write the handoff file above.
4. Start the helper at logon with highest privileges, for example with a scheduled task. Keep a single instance.
5. Leave Smooth unelevated. It only reads the file.

The helper is specific to that machine or that OEM. Smooth only needs the file.

## What this is not

Smooth does not ship a helper, and it does not include vendor WMI ids. Each OEM exposes temperature in its own way. A helper that works on one laptop may do nothing on another.
