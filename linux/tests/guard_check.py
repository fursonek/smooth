import json
import os
import signal
import subprocess
import time
from pathlib import Path

from gi.repository import Gio, GLib

settings=Gio.Settings.new('org.gnome.shell')
uuid='smooth@fursonek.linux'
dock='ubuntu-dock@ubuntu.com'
runtime=Path(os.environ['XDG_RUNTIME_DIR'])
assert runtime.parent.name.startswith('rollback.')
def state(name):
    return Gio.bus_get_sync(Gio.BusType.SESSION, None).call_sync('org.gnome.Shell.Extensions','/org/gnome/Shell/Extensions',
        'org.gnome.Shell.Extensions','GetExtensionInfo', GLib.Variant('(s)',(name,)),None,
        Gio.DBusCallFlags.NONE,4000,None).unpack()[0].get('state')
def wait(check):
    for _ in range(100):
        while GLib.MainContext.default().iteration(False):pass
        if check():
            return
        time.sleep(.1)
    raise RuntimeError((state(dock),state(uuid),snapshot()))
def snapshot():
    return [settings.get_strv(k) for k in ['enabled-extensions','disabled-extensions']]
original=snapshot()
wait(lambda:state(dock)==1)
for mode in ['trial','normal','kill','re-enable','login']:
    if mode=='login':
        subprocess.run(['./smooth','--autostart','on'],check=True)
    subprocess.run(['./smooth']+(['--try'] if mode=='trial' else ['--login'] if mode=='login' else []),check=True)
    wait(lambda:state(uuid)==1 and (state(dock)==1)==(mode=='trial'))
    token=json.loads((runtime/'smooth-session.json').read_text())['token']
    ready=json.loads((runtime/f'smooth-{token}.ready').read_text())
    assert ready['frontend']==json.loads(Path('extension/metadata.json').read_text())['version']
    pid=ready['pid']
    assert Path(f'/proc/{pid}/exe').resolve().parent==Path(os.environ['XDG_DATA_HOME'])/'gnome-shell/extensions'/uuid
    guard_path=Path(f'/proc/{pid}/exe').resolve().with_name('smooth-guard')
    def watching():
        for process in Path('/proc').glob('[0-9]*'):
            try:
                if (process/'exe').readlink()==guard_path and token.encode() in (process/'cmdline').read_bytes().split(b'\0'):
                    return any('Pid:\t'+str(pid)+'\n' in fd.read_text() for fd in (process/'fdinfo').iterdir())
            except (FileNotFoundError, PermissionError, ProcessLookupError):
                continue
        return False
    wait(watching)
    if mode=='kill':
        os.kill(pid,signal.SIGKILL)
    else:
        subprocess.run(['./smooth','--quit' if mode=='trial' else '--restore'],check=True)
    wait(lambda:state(uuid)!=1 and state(dock)==1 and snapshot()==original)
    if mode=='login':
        assert not (Path(os.environ['XDG_CONFIG_HOME'])/'autostart/smooth.desktop').exists()
    print(mode,'PASS',state(dock),snapshot(),flush=True)
    time.sleep(.4)
