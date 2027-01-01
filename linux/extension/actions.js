import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as SystemActions from 'resource:///org/gnome/shell/misc/systemActions.js';
import { hop } from './touch.js';
import { schedule } from './desktop.js';

export function run(args, done = null, input = null) {
    try {
        const flags = done ? Gio.SubprocessFlags.STDOUT_PIPE | Gio.SubprocessFlags.STDERR_PIPE : 0;
        const proc = Gio.Subprocess.new(args, flags | (input === null ? 0 : Gio.SubprocessFlags.STDIN_PIPE));
        if (done || input !== null)
            proc.communicate_utf8_async(input, null, (p, result) => {
                let stdout = '',
                    stderr = '';
                try {
                    [, stdout, stderr] = p.communicate_utf8_finish(result);
                } catch (e) {
                    stderr = e.message;
                }
                done?.(stdout?.trim() ?? '', p.get_successful(), stderr);
            });
        return proc;
    } catch (e) {
        if (done) done('', false, e.message);
        else Main.notifyError('Smooth', e.message);
        return null;
    }
}
const pages = {
    devices: 'system',
    'network-vpn': 'network',
    'network-mobilehotspot': 'wifi',
    signinoptions: 'users',
    deviceencryption: 'privacy',
    display: 'display',
    sound: 'sound',
    bluetooth: 'bluetooth',
    'network-wifi': 'wifi',
    network: 'network',
    'personalization-background': 'appearance',
    'personalization-colors': 'appearance',
    appsfeatures: 'applications',
    defaultapps: 'default-apps',
    startupapps: 'applications',
    windowsupdate: 'system',
    powersleep: 'power',
    storagesense: 'system',
    mousetouchpad: 'mouse',
    'easeofaccess-keyboard': 'keyboard',
    regionlanguage: 'region',
    dateandtime: 'datetime',
    printers: 'printers',
    yourinfo: 'users',
    privacy: 'privacy',
    taskbar: 'ubuntu',
    about: 'about',
    easeofaccess: 'universal-access',
    'privacy-location': 'privacy',
    notifications: 'notifications',
    'privacy-notifications': 'notifications',
};
export function open(uri) {
    if (
        [
            'gnome-disks',
            'gnome-logs',
            '/usr/bin/gnome-system-monitor',
            '/usr/bin/nautilus',
            '/usr/bin/xdg-terminal-exec',
        ].includes(uri)
    )
        return run([
            uri === '/usr/bin/gnome-system-monitor' ? (GLib.find_program_in_path('resources') ?? uri) : uri,
        ]);
    const locations = {
        'shell:Downloads': GLib.UserDirectory.DIRECTORY_DOWNLOAD,
        'shell:Personal': GLib.UserDirectory.DIRECTORY_DOCUMENTS,
        'shell:My Pictures': GLib.UserDirectory.DIRECTORY_PICTURES,
    };
    if (Object.hasOwn(locations, uri))
        return open(GLib.get_user_special_dir(locations[uri]) ?? GLib.get_home_dir());
    if (uri.startsWith('shell:::'))
        return run([
            'gnome-control-center',
            uri.includes('7007ACC7') ? 'network' : uri.includes('025A5937') ? 'power' : 'privacy',
        ]);
    if (uri === 'ms-screenclip:') return Main.screenshotUI.open();
    if (uri === 'taskmgr.exe') return run([GLib.find_program_in_path('resources') ?? 'gnome-system-monitor']);
    if (uri === 'ms-settings:nightlight') {
        const s = new Gio.Settings({ schema_id: 'org.gnome.settings-daemon.plugins.color' });
        s.set_boolean('night-light-enabled', !s.get_boolean('night-light-enabled'));
        return;
    }
    if (uri === 'ms-settings-connectabledevices:devicediscovery')
        return run(['gnome-control-center', 'sharing']);
    if (uri === 'windowsdefender:') return run(['gnome-control-center', 'privacy']);
    if (uri.startsWith('ms-settings:')) {
        const p = pages[uri.slice('ms-settings:'.length)];
        return run(p ? ['gnome-control-center', p] : ['gnome-control-center']);
    }
    if (uri.startsWith('/')) uri = Gio.File.new_for_path(uri).get_uri();
    Gio.AppInfo.launch_default_for_uri_async(
        uri,
        global.create_app_launch_context(0, -1),
        null,
        (_, result) => {
            try {
                Gio.AppInfo.launch_default_for_uri_finish(result);
            } catch (e) {
                Main.notifyError('Smooth', e.message);
            }
        },
    );
}

function removePackage(info, id) {
    const path = info.get_filename();
    const settings = () => run(['gnome-control-center', 'applications', id]);
    if (!path?.startsWith('/usr/share/applications/')) return settings();
    // Resolve the installed file's owner. Never infer a package name from an
    // app title or run a desktop file's Exec command for removal. APT presents
    // dependencies and asks in the visible terminal before removing anything.
    run(['dpkg-query', '--search', '--', path], (result, ok) => {
        const parts = /^([a-z0-9][a-z0-9+.-]*(?::[a-z0-9-]+)?): ([^\n]+)$/.exec(result);
        if (!ok || !parts || parts[2] !== path) return settings();
        run([
            'gnome-terminal',
            '--',
            'pkexec',
            '/usr/bin/apt-get',
            '-o',
            'APT::Get::Assume-Yes=false',
            '-o',
            'APT::Get::Show-Upgraded=true',
            'remove',
            '--',
            parts[1],
        ]);
    });
}

export function effect(shell, [op, id, arg, ...args]) {
    const win = shell.windows.get(id);
    const app = typeof id === 'string' ? shell.appSystem.lookup_app(id) : null;
    switch (op) {
        case 'overview':
            Main.overview.toggle();
            break;
        case 'desktopAt':
        case 'newDesktop':
        case 'closeDesktop': {
            const wm = global.workspace_manager;
            const time = global.get_current_time();
            if (op === 'desktopAt') wm.get_workspace_by_index(id)?.activate(time);
            else if (op === 'closeDesktop') {
                if (wm.n_workspaces > 1) wm.remove_workspace(wm.get_active_workspace(), time);
            } else {
                const last = wm.get_workspace_by_index(wm.n_workspaces - 1);
                if (
                    last !== wm.get_active_workspace() &&
                    !last.list_windows().some((w) => !w.is_on_all_workspaces())
                )
                    last.activate(time);
                else wm.append_new_workspace(true, time);
            }
            break;
        }
        case 'jump':
            app?.get_app_info()?.launch_action(arg, global.create_app_launch_context(0, -1));
            break;
        case 'document':
            app?.get_app_info()?.launch(
                [Gio.File.new_for_path(arg)],
                global.create_app_launch_context(0, -1),
            );
            break;
        case 'runDialog':
            Main.openRunDialog();
            break;
        case 'terminal':
            run(['xdg-terminal-exec', ...(id ? ['sudo', '-i'] : [])]);
            break;
        case 'emptyBin':
            run(['zenity', '--question', '--text=Empty the trash permanently?'], (_, ok) => {
                if (ok) run(['gio', 'trash', '--empty']);
            });
            break;
        case 'unlist': {
            const list = new GLib.BookmarkFile();
            const path = GLib.get_user_data_dir() + '/recently-used.xbel';
            try {
                list.load_from_file(path);
                list.remove_item(Gio.File.new_for_path(id).get_uri());
                list.to_file(path);
            } catch (e) {
                Main.notifyError('Smooth', e.message);
            }
            break;
        }
        case 'here':
            open(GLib.get_user_config_dir() + '/smooth');
            break;
        case 'install':
            run([shell.path + '/smooth', '--install']);
            break;
        case 'importSettings':
        case 'exportSettings':
        case 'chooseTool': {
            const save = op === 'exportSettings';
            run(
                [
                    'zenity',
                    '--file-selection',
                    ...(save ? ['--save', '--confirm-overwrite', '--filename=smooth.toml'] : []),
                    ...(op === 'chooseTool' ? ['--filename=/usr/bin/'] : ['--file-filter=*.toml']),
                ],
                (path, ok) => {
                    if (ok) shell.send({ op, path, key: id });
                },
            );
            break;
        }
        case 'customTool':
            run(arg ? [id, arg] : [id]);
            break;
        case 'feedback':
            Main.notify('Smooth', id);
            break;
        case 'ocr': {
            if (
                typeof id !== 'string' ||
                !id.startsWith('/') ||
                !GLib.file_test(id, GLib.FileTest.IS_REGULAR)
            )
                break;
            const packaged = GLib.file_test(shell.path + '/ocr/tesseract', GLib.FileTest.IS_EXECUTABLE);
            const cmd = packaged
                ? [shell.path + '/ocr/tesseract', id, 'stdout', '--tessdata-dir', shell.path + '/ocr']
                : ['tesseract', id, 'stdout'];
            run(cmd, (text, ok) => {
                if (!shell.connection || Main.sessionMode.isLocked) return;
                if (ok && text) St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, text);
                Main.notify(
                    'Smooth',
                    ok
                        ? text
                            ? 'Text copied to the clipboard'
                            : 'No text detected'
                        : 'Text recognition needs Tesseract and language data.',
                );
            });
            break;
        }
        case 'desktop': {
            const ws = global.workspace_manager.get_active_workspace();
            const hidden = (shell.hiddenWindows ??= new Map());
            const saved = hidden.get(ws);
            if (saved) {
                for (const w of saved) if ([...shell.windows.values()].includes(w)) w.unminimize();
                hidden.delete(ws);
            } else {
                const current = [...shell.windows.values()].filter(
                    (w) => w.located_on_workspace(ws) && !w.minimized && w.can_minimize(),
                );
                for (const w of current) w.minimize();
                hidden.set(ws, current.reverse());
            }
            break;
        }
        case 'activate':
            if (win) Main.activateWindow(win);
            break;
        case 'minimize':
            win?.minimize();
            break;
        case 'closeWindow':
            win?.delete(global.get_current_time());
            break;
        case 'closeApp':
            for (const w of shell.forApp(id)) w.delete(global.get_current_time());
            break;
        case 'killApp':
            for (const w of shell.forApp(id)) w.kill();
            break;
        case 'launch':
        case 'new':
        case 'admin': {
            for (const p of shell.planes.values()) {
                const view = p.views.get(p.monitor.index + '/Apps');
                if (view) hop(view, id);
            }
            if (id.startsWith('steam:')) return open(id);
            if (!app) break;
            if (op === 'admin') {
                const info = app.get_app_info();
                const cmdline = info?.get_commandline();
                if (!cmdline) break;
                const [parsed, argv] = GLib.shell_parse_argv(cmdline);
                if (!parsed || !argv?.length) break;
                const icon = info.get_icon()?.to_string();
                const command = argv
                    .filter((s) => !/^%[fFuU]$/.test(s))
                    .flatMap((s) =>
                        s === '%i'
                            ? icon
                                ? ['--icon', icon]
                                : []
                            : [
                                  s
                                      .replaceAll('%c', info.get_name())
                                      .replaceAll('%k', info.get_filename() ?? '')
                                      .replaceAll('%%', '%'),
                              ],
                    );
                if (!command.length) break;
                run(['pkexec', ...command], (_, ok, err) => {
                    if (!ok && err) Main.notifyError('Smooth', err);
                });
            } else if (op === 'new' && app.can_open_new_window()) app.open_new_window(-1);
            else app.activate();
            break;
        }
        case 'remove': {
            if (id.startsWith('steam://rungameid/')) return open(id.replace('rungameid', 'uninstall'));
            const info = app?.get_app_info();
            const flatpak = info?.get_string('X-Flatpak');
            const snap = info?.get_string('X-SnapInstanceName');
            if (flatpak) run(['gnome-terminal', '--', 'flatpak', 'uninstall', '--', flatpak]);
            else if (snap) open('snap://' + encodeURIComponent(snap));
            else if (info) removePackage(info, id);
            break;
        }
        case 'session': {
            if (id === 'Hibernate') return run(['systemctl', 'hibernate']);
            const action = {
                Lock: 'activateLockScreen',
                Sleep: 'activateSuspend',
                SignOut: 'activateLogout',
                Restart: 'activateRestart',
                ShutDown: 'activatePowerOff',
            }[id];
            if (action) SystemActions.getDefault()[action]();
            break;
        }
        case 'chooseIcon':
            run(['zenity', '--file-selection', '--file-filter=*.png *.svg *.jpg *.webp'], (path, ok) => {
                if (ok) shell.send({ op: 'icon', key: id, path });
            });
            break;
        case 'files':
            schedule(shell, 'searchWait', 150, () => {
                run(['localsearch', 'search', '--files', '--limit=8', '--', id], (out, ok) => {
                    if (!ok) return;
                    const files = out
                        .split('\n')
                        .map((s) => s.trim())
                        .filter((s) => s.startsWith('file:'))
                        .map((url) => {
                            const f = Gio.File.new_for_uri(url);
                            return { name: f.get_basename(), path: f.get_path(), folder: false };
                        })
                        .filter((f) => f.path);
                    shell.send({ op: 'files', key: id, files });
                });
            });
            break;
        case 'open':
            open(id);
            break;
        case 'reveal': {
            const f = Gio.File.new_for_commandline_arg(id);
            Gio.DBus.session.call(
                'org.freedesktop.FileManager1',
                '/org/freedesktop/FileManager1',
                'org.freedesktop.FileManager1',
                'ShowItems',
                new GLib.Variant('(ass)', [[f.get_uri()], '']),
                null,
                Gio.DBusCallFlags.NONE,
                5000,
                null,
                null,
            );
            break;
        }
        case 'wallpaper': {
            const key =
                shell.settings.get_string('color-scheme') === 'prefer-dark'
                    ? 'picture-uri-dark'
                    : 'picture-uri';
            shell.desktop.bg.set_string(key, Gio.File.new_for_commandline_arg(id).get_uri());
            break;
        }
        case 'timerDone':
            global.display
                .get_sound_player()
                .play_from_theme(shell.data.home.ring ? 'alarm-clock-elapsed' : 'complete', id, null);
            if (!shell.data.notifications || shell.data.bar.hide === 'always') Main.notify('Smooth', id);
            break;
        case 'quit':
        case 'restore':
            run([shell.path + '/smooth', op === 'quit' ? '--quit' : '--restore']);
            break;
        default:
            return (
                shell.services?.effect(op, id, arg, ...args) ||
                shell.inbox?.effect(op, id, arg, ...args) ||
                shell.sources?.effect(op, id, arg, ...args) ||
                shell.media?.effect(op, id, arg, ...args) ||
                shell.tray?.effect(op, id, arg, ...args) ||
                shell.exporter?.effect(op, id, arg, ...args)
            );
    }
}
