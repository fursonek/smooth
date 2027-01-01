import { getInputSourceManager } from 'resource:///org/gnome/shell/ui/status/keyboard.js';
import GObject from 'gi://GObject';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import NM from 'gi://NM';
import Gvc from 'gi://Gvc';
import Shell from 'gi://Shell';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import { getMixerControl } from 'resource:///org/gnome/shell/ui/status/volume.js';
import { run } from './actions.js';
import { schedule } from './desktop.js';

export class Signals {
    constructor() {
        this.ids = [];
    }
    watch(object, names, fn) {
        if (!object) return;
        for (const name of names.split(' ')) this.ids.push([object, object.connect(name, fn)]);
    }
    clear() {
        for (const [o, id] of this.ids) {
            if (o instanceof GObject.Object) GObject.signal_handler_disconnect(o, id);
            else o.disconnect(id);
        }
        this.ids = [];
    }
}
const profiles = ['power-saver', 'balanced', 'performance'];
const modes = ['Efficiency', 'Balanced', 'Performance'];
const profileBus = 'org.freedesktop.UPower.PowerProfiles';
const profilePath = '/org/freedesktop/UPower/PowerProfiles';
const prop = (p, key) => p?.get_cached_property(key)?.recursiveUnpack();
const ssid = (a) => (a?.get_ssid() ? NM.utils_ssid_to_utf8(a.get_ssid().get_data()) : '');

export class System extends Signals {
    constructor(shell) {
        super();
        this.shell = shell;
        this.devices = new Signals();
        this.streams = new Signals();
        this.scales = new Signals();
        this.cancel = new Gio.Cancellable();
        const qs = Main.panel.statusArea.quickSettings;
        this.bt = qs._bluetooth?._client;
        this.rfkill = qs._rfkill?._proxy;
        this.watch(this.rfkill, 'g-properties-changed', () => this.queueNetwork());
        this.color = new Gio.Settings({ schema_id: 'org.gnome.settings-daemon.plugins.color' });
        const night = () => this.send({ night: this.color.get_boolean('night-light-enabled') });
        this.watch(this.color, 'changed::night-light-enabled', night);
        night();
        this.inputManager = getInputSourceManager();
        const inputs = () =>
            this.send({
                layout: this.inputManager.currentSource?.index ?? 0,
                layouts: Object.values(this.inputManager.inputSources ?? {}).map((s) => ({
                    id: s.index,
                    name: s.displayName,
                    short: s.shortName,
                    language: s.id,
                    region: '',
                })),
            });
        this.watch(this.inputManager, 'current-source-changed sources-changed', inputs);
        inputs();
        this.camera = qs._camera?._cameraMonitor ?? new Shell.CameraMonitor();
        this.mixer = getMixerControl();
        this.watch(this.camera, 'notify::cameras-in-use', () => this.audio());
        this.watch(this.mixer, 'state-changed stream-added stream-removed default-sink-changed', () =>
            schedule(this, 'audioWait', 30, () => this.audio()),
        );
        this.watch(Main.brightnessManager, 'changed', () => this.brightness());
        this.watch(this.bt, 'devices-changed notify::active', () => this.network());
        this.external = new Map();
        this.ddcGeneration = 0;
        this.watch(Main.layoutManager, 'monitors-changed', () => this.displays());
        this.audio();
        this.brightness();
        this.displays();
        this.network();
        NM.Client.new_async(this.cancel, (_, res) => {
            let client;
            try {
                client = NM.Client.new_finish(res);
            } catch {
                return;
            }
            if (this.cancel.is_cancelled()) return;
            this.nm = client;
            this.watch(
                client,
                'notify::primary-connection notify::wireless-enabled device-added device-removed connection-added connection-removed',
                () => this.queueNetwork(),
            );
            this.network();
        });
        const power = (bus, path, iface, field) =>
            Gio.DBusProxy.new_for_bus(
                Gio.BusType.SYSTEM,
                Gio.DBusProxyFlags.DO_NOT_AUTO_START,
                null,
                bus,
                path,
                iface,
                this.cancel,
                (_, res) => {
                    if (this.cancel.is_cancelled()) return;
                    try {
                        this[field] = Gio.DBusProxy.new_for_bus_finish(res);
                    } catch {
                        return;
                    }
                    this.watch(this[field], 'g-properties-changed', () => this.power());
                    this.power();
                },
            );
        power(
            'org.freedesktop.UPower',
            '/org/freedesktop/UPower/devices/DisplayDevice',
            'org.freedesktop.UPower.Device',
            'battery',
        );
        power(profileBus, profilePath, profileBus, 'profiles');
    }
    send(data) {
        this.shell.send({ op: 'state', ...data });
    }
    power() {
        const index = profiles.indexOf(prop(this.profiles, 'ActiveProfile'));
        const get = (k) => prop(this.battery, k);
        const battery = get('IsPresent')
            ? {
                  percent: Math.round(get('Percentage')),
                  plugged: ![2, 3, 6].includes(get('State')),
                  charging: get('State') === 1,
                  saver: index === 0,
                  minutes: Math.round(Number(get('TimeToEmpty') || get('TimeToFull') || 0) / 60) || null,
              }
            : null;
        const plans = (prop(this.profiles, 'Profiles') ?? [])
            .map((p) => ({ name: p.Profile, id: profiles.indexOf(p.Profile) }))
            .filter((p) => p.id >= 0)
            .map((p) => ({ ...p, active: p.id === index }));
        this.send({ saver: index === 0 ? 1 : 0, battery, mode: modes[index] ?? null, plans });
    }
    displays() {
        const gen = ++this.ddcGeneration;
        this.external.clear();
        if (!GLib.find_program_in_path('ddcutil')) return;
        for (const logical of global.backend.get_monitor_manager().get_logical_monitors()) {
            const monitor = logical.get_number(),
                physical = logical.get_monitors().filter((m) => m.is_active());
            if (
                physical.length !== 1 ||
                physical[0].is_builtin() ||
                physical[0].is_virtual() ||
                physical[0].get_backlight()
            )
                continue;
            const connector = physical[0].get_connector();
            run([this.shell.path + '/ddc', connector], (result, ok) => {
                if (!ok || gen !== this.ddcGeneration || this.cancel.is_cancelled()) return;
                let parsed;
                try {
                    parsed = JSON.parse(result);
                } catch {
                    return;
                }
                const [current, max] = parsed;
                if (max > 0) {
                    this.external.set(monitor, { connector, max, value: current / max });
                    this.brightness();
                }
            });
        }
    }
    setBrightness(monitor, value) {
        const native = this.monitors.get(monitor);
        if (native) {
            native.value = value;
            return;
        }
        const ddc = this.external.get(monitor);
        if (!ddc) return;
        ddc.value = value;
        this.brightness(ddc);
        schedule(ddc, 'send', 130, () => {
            if (this.external.get(monitor) !== ddc) return;
            run([this.shell.path + '/ddc', ddc.connector, String(Math.round(value * ddc.max))], (_, ok) => {
                if (!ok && !this.cancel.is_cancelled()) this.displays();
            });
        });
    }
    brightness(osd) {
        this.scales.clear();
        this.monitors = new Map();
        const brightness = (Main.brightnessManager?.scales ?? []).map((s) => {
            const monitor = s.monitor.get_number();
            this.monitors.set(monitor, s);
            this.scales.watch(s, 'notify::value', () => this.brightness(s));
            return { monitor, level: s.value };
        });
        for (const [monitor, s] of this.external)
            if (!this.monitors.has(monitor)) brightness.push({ monitor, level: s.value });
        this.send({ brightness, ...(osd ? { osd: true, level: osd.value } : {}) });
    }
    app(s) {
        const id = s.get_application_id() || s.get_name() || '';
        const a =
            this.shell.appSystem.lookup_app(id + '.desktop') ??
            this.shell.appSystem.lookup_desktop_wmclass(id);
        return a?.get_id() ?? id;
    }
    audio(osd = false) {
        this.streams.clear();
        const m = this.mixer;
        if (m.get_state() !== Gvc.MixerControlState.READY) return;
        const sink = m.get_default_sink();
        this.sinkName = sink?.name;
        const level = (s) => (s ? Math.min(1, s.volume / m.get_vol_max_norm()) : 0);
        this.streams.watch(sink, 'notify::volume notify::is-muted', () => this.queueAudio(true));
        this.streams.watch(sink, 'notify::port', () => this.queueAudio(false));
        const devices = m.get_sinks().map((s) => ({
            id: String(s.id),
            name: s.description || s.name || '',
            headphones: /head(phone|set)/i.test(s.description ?? ''),
        }));
        const sessions = new Map();
        this.inputs = new Map();
        for (const s of m.get_sink_inputs()) {
            if (s.is_event_stream) continue;
            this.streams.watch(s, 'notify::volume notify::is-muted notify::state', () =>
                this.queueAudio(false),
            );
            const exe = this.app(s);
            if (!this.inputs.has(exe)) this.inputs.set(exe, []);
            this.inputs.get(exe).push(s);
            const prev = sessions.get(exe);
            sessions.set(exe, {
                exe,
                volume: Math.max(level(s), prev?.volume ?? 0),
                muted: s.is_muted && (prev?.muted ?? true),
                playing: s.is_running() || !!prev?.playing,
            });
        }
        const mic = m.get_default_source();
        this.streams.watch(mic, 'notify::is-muted', () => this.queueAudio(false));
        const sound = {
            quiet: mic?.is_muted ?? null,
            devices,
            device: String(sink?.id ?? ''),
            volume: level(sink),
            muted: !!sink?.is_muted,
            sessions: [...sessions.values()],
        };
        const ignored = ['org.gnome.VolumeControl', 'org.PulseAudio.pavucontrol', 'org.gnome.Shell'];
        const microphone = m
            .get_source_outputs()
            .filter(
                (s) =>
                    s.name !== 'Smooth output meter' &&
                    !ignored.includes(s.get_application_id()) &&
                    !s.is_virtual(),
            )
            .map((s) => this.app(s));
        this.send({
            sound,
            osd,
            privacy: { microphone, camera: this.camera.cameras_in_use ? ['Camera'] : [] },
        });
    }
    queueAudio(volume) {
        this.osd ||= volume;
        schedule(this, 'audioWait', 20, () => {
            this.audio(this.osd);
            this.osd = false;
        });
    }
    queueNetwork() {
        schedule(this, 'networkWait', 60, () => this.network());
    }
    network() {
        this.devices.clear();
        const c = this.nm;
        const d = c?.get_devices().find((device) => device instanceof NM.DeviceWifi);
        this.wifi = d;
        const bt = this.bt;
        const btList = bt ? [...bt.getDevices()] : [];
        this.addresses = btList.map((b) => b.address);
        const devices = bt
            ? btList.map((b, i) => ({
                  container: i + 1,
                  kind: b.icon?.replace(/^audio-/, '') ?? '',
                  audio: b.icon?.startsWith('audio-') ?? false,
                  name: b.alias || b.name || '',
                  connected: b.connected,
                  battery: b.battery_percentage > 0 ? Math.round(b.battery_percentage) : null,
              }))
            : [];
        const activeIds = new Set((c?.get_active_connections() ?? []).map((a) => a.get_uuid()));
        this.vpns = (c?.get_connections() ?? []).filter((conn) =>
            ['vpn', 'wireguard'].includes(conn.get_connection_type()),
        );
        const vpns = this.vpns.map((conn) => ({
            name: conn.get_id(),
            connected: activeIds.has(conn.get_uuid()),
        }));
        const primary = c?.get_primary_connection();
        const active = d?.get_active_access_point();
        const saved = new Map();
        for (const con of c?.get_connections() ?? []) {
            const wifi = con.get_setting_wireless();
            if (wifi?.get_ssid()) saved.set(ssid(wifi), con.get_uuid());
        }
        this.devices.watch(
            d,
            'notify::active-access-point access-point-added access-point-removed notify::state',
            () => this.queueNetwork(),
        );
        this.devices.watch(active, 'notify::strength', () => this.queueNetwork());
        const list = new Map();
        for (const a of d?.get_access_points() ?? []) {
            const name = ssid(a);
            const prev = list.get(name);
            if (!name || prev?.connected || (prev?.signal >= a.strength && a !== active)) continue;
            list.set(name, {
                ssid: name,
                signal: a.strength,
                connected: a === active,
                profile: saved.get(name) ?? '',
                known: saved.has(name),
                secure:
                    !!(a.get_flags() & NM['80211ApFlags'].PRIVACY) ||
                    !!a.get_wpa_flags() ||
                    !!a.get_rsn_flags(),
            });
        }
        this.networks = [...list.values()].sort(
            (a, b) => Number(b.connected) - Number(a.connected) || b.signal - a.signal,
        );
        this.send({
            net: {
                online: !!primary,
                vpns,
                airplane: this.rfkill?.AirplaneMode ?? null,
                hotspot: d ? d.get_mode() === NM['80211Mode'].AP : null,
                name: ssid(active) || primary?.get_id() || '',
                wireless: !!active,
                bars: Math.min(4, Math.ceil((active?.strength ?? 0) / 25)),
                wifi: d ? c.wireless_enabled : null,
                networks: this.networks,
                scanning: !!this.scanning,
                blocked: !!d && !c.wireless_hardware_enabled,
                failed: this.failed ?? null,
                bluetooth: bt?.active ?? null,
                devices,
            },
        });
    }
    volume(s, value) {
        if (!s) return;
        s.volume = Math.round(value * this.mixer.get_vol_max_norm());
        s.push_volume();
        if (s.is_muted !== (value === 0)) s.change_is_muted(value === 0);
    }
    effect(op, id, arg) {
        const m = this.mixer;
        const sink = m.get_default_sink();
        switch (op) {
            case 'volume':
                this.volume(sink, id);
                break;
            case 'mute':
                if (sink) sink.change_is_muted(!sink.is_muted);
                break;
            case 'mixer':
                for (const s of this.inputs?.get(id) ?? []) this.volume(s, arg);
                break;
            case 'muteApp':
                for (const s of this.inputs?.get(id) ?? []) s.change_is_muted(arg);
                break;
            case 'output': {
                const s = m.get_sinks().find((o) => String(o.id) === id);
                if (s) m.set_default_sink(s);
                break;
            }
            case 'brightness':
                this.setBrightness(id, arg);
                break;
            case 'plan':
            case 'mode': {
                const v = profiles[op === 'mode' ? modes.indexOf(id) : id];
                if (v)
                    Gio.DBus.system.call(
                        profileBus,
                        profilePath,
                        'org.freedesktop.DBus.Properties',
                        'Set',
                        new GLib.Variant('(ssv)', [profileBus, 'ActiveProfile', new GLib.Variant('s', v)]),
                        null,
                        0,
                        5000,
                        this.cancel,
                        (bus, result) => {
                            try {
                                bus.call_finish(result);
                            } catch (e) {
                                if (!this.cancel.is_cancelled()) Main.notifyError('Smooth', e.message);
                            }
                        },
                    );
                break;
            }
            case 'bluetooth':
                if (this.bt && this.bt.active !== id) this.bt.toggleActive();
                break;
            case 'keyboard':
                this.inputManager.inputSources[id]?.activate(true);
                break;
            case 'quietMic':
                m.get_default_source()?.change_is_muted(id);
                break;
            case 'night':
                this.color.set_boolean('night-light-enabled', id);
                break;
            case 'dark':
                this.shell.settings.set_string('color-scheme', id ? 'prefer-dark' : 'default');
                break;
            case 'airplane':
                if (this.rfkill) this.rfkill.AirplaneMode = id;
                break;
            case 'hotspot':
                if (this.wifi) {
                    if (id) run(['gnome-control-center', 'wifi']);
                    else if (this.wifi.get_mode() === NM['80211Mode'].AP)
                        run(['nmcli', 'device', 'disconnect', this.wifi.get_iface()]);
                }
                break;
            case 'vpn': {
                const vpn = this.vpns?.find((c) => c.get_id() === id);
                if (vpn)
                    run(['nmcli', 'connection', arg ? 'up' : 'down', 'uuid', vpn.get_uuid()], () =>
                        this.queueNetwork(),
                    );
                break;
            }
            case 'device': {
                const address = this.addresses?.[id - 1];
                if (address)
                    run(['bluetoothctl', arg ? 'connect' : 'disconnect', address], () => this.queueNetwork());
                break;
            }
            case 'forget': {
                const uuid = this.networks.find((n) => n.ssid === id)?.profile;
                if (uuid) run(['nmcli', 'connection', 'delete', 'uuid', uuid], () => this.queueNetwork());
                break;
            }
            case 'wifi':
                run(['nmcli', 'radio', 'wifi', id ? 'on' : 'off']);
                break;
            case 'scan':
                if (this.wifi && !this.scanning) {
                    this.scanning = true;
                    this.failed = null;
                    this.network();
                    this.wifi.request_scan_async(this.cancel, (wifi, result) => {
                        try {
                            wifi.request_scan_finish(result);
                        } catch (e) {
                            this.failed = e.message;
                        }
                        this.scanning = false;
                        if (!this.cancel.is_cancelled()) this.network();
                    });
                }
                break;
            case 'disconnect':
                if (this.wifi) run(['nmcli', 'device', 'disconnect', this.wifi.get_iface()]);
                break;
            case 'connect': {
                const net = this.networks.find((n) => n.ssid === id);
                if (!net || !this.wifi) break;
                const args = net.known
                    ? ['connection', 'up', 'uuid', net.profile]
                    : ['device', 'wifi', 'connect', net.ssid, 'ifname', this.wifi.get_iface()];
                // NetworkManager chooses WPA2 vs SAE. Never expose the secret in argv.
                run(
                    ['nmcli', '--wait', '35', '--ask', ...args],
                    (_, ok, err) => {
                        this.failed = ok ? null : net.ssid;
                        if (!this.cancel.is_cancelled()) this.network();
                    },
                    arg ? arg + '\n' : '',
                );
                break;
            }
            default:
                return false;
        }
        return true;
    }
    destroy() {
        this.cancel.cancel();
        for (const d of this.external.values()) d.send?.();
        this.audioWait?.();
        this.networkWait?.();
        this.devices.clear();
        this.streams.clear();
        this.scales.clear();
        this.clear();
    }
}
