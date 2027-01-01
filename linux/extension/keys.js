import Clutter from 'gi://Clutter';
import Shell from 'gi://Shell';
import St from 'gi://St';
import Meta from 'gi://Meta';
import GObject from 'gi://GObject';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const normal = Shell.ActionMode.NORMAL;
const common = normal | Shell.ActionMode.OVERVIEW;
const popup = common | Shell.ActionMode.POPUP;
const shift = Clutter.ModifierType.SHIFT_MASK;
const ctrl = Clutter.ModifierType.CONTROL_MASK;
const alt = Clutter.ModifierType.MOD1_MASK;
export class Keys {
    constructor(shell) {
        this.shell = shell;
        this.undo = [];
        this.grabs = new Map();
        global.display.connectObject('accelerator-activated', (_, id) => this.grabs.get(id)?.(), this);
    }
    open(key, options = {}) {
        const monitor = global.display.get_current_monitor();
        this.shell.send({ op: 'open', key, monitor, toggle: true, ...options });
    }
    custom(name, mode, original, fn) {
        if (!original) return;
        Main.wm.setCustomKeybindingHandler(name, mode, (...args) => {
            if (Main.actionMode !== normal || fn(...args) === false) original(...args);
        });
        this.undo.push(() => Main.wm.setCustomKeybindingHandler(name, mode, original));
    }
    grab(key, fn) {
        const id = global.display.grab_accelerator(key, Meta.KeyBindingFlags.IGNORE_AUTOREPEAT);
        if (!id) return;
        this.grabs.set(id, fn);
        Main.wm.allowKeybinding(Meta.external_binding_name_for_action(id), normal);
    }
    configure(data) {
        const { win_key: win, alt_tab: tab, clips_key: clips } = data.general;
        const signature = [win, tab, clips, data.clipboard].join();
        if (!this.shell.trial && this.signature !== signature) {
            this.reset();
            this.signature = signature;
            const wm = Main.wm;
            if (win) {
                const owner = GObject.signal_handler_find(global.display, { signalId: 'overlay-key' });
                if (owner) GObject.signal_handler_block(global.display, owner);
                const id = global.display.connect('overlay-key', () => {
                    if (Main.sessionMode.isLocked) return;
                    if (Main.overview.visible) Main.overview.hide();
                    else if (Main.actionMode === normal) this.open('start');
                });
                this.undo.push(() => {
                    global.display.disconnect(id);
                    if (owner && GObject.signal_handler_is_connected(global.display, owner))
                        GObject.signal_handler_unblock(global.display, owner);
                });
                const controls = Main.overview._overview?._controls;
                this.custom(
                    'toggle-application-view',
                    common,
                    controls?._toggleAppsPage?.bind(controls),
                    () => this.open('quick'),
                );
                this.custom('toggle-quick-settings', popup, wm._toggleQuickSettings.bind(wm), () =>
                    this.open('start'),
                );
                this.custom(
                    'focus-active-notification',
                    common,
                    Main.messageTray._expandActiveNotification.bind(Main.messageTray),
                    () => this.open('notes'),
                );
                this.grab('<Control>Escape', () => this.open('start'));
                this.grab('<Super>x', () => this.open('tools'));
                this.grab('<Super>b', () => this.open('tray'));
                this.grab('<Super><Control>v', () => this.open('sound', { mixer: true }));
                for (let i = 1; i <= 9; i++) {
                    const shortcut = (fresh) =>
                        this.shell.send({
                            op: 'shortcut',
                            new: fresh,
                            id: i - 1,
                            monitor: global.display.get_current_monitor(),
                        });
                    this.custom('switch-to-application-' + i, common, wm._switchToApplication.bind(wm), () =>
                        shortcut(false),
                    );
                    this.grab('<Super><Shift>' + i, () => shortcut(true));
                }
            }
            if (clips && data.clipboard)
                this.custom('toggle-message-tray', popup, wm._toggleCalendar.bind(wm), (_d, _w, e) => {
                    if (e.get_key_symbol() === Clutter.KEY_m) return false;
                    this.open('clips');
                });
            if (tab)
                for (const name of [
                    'switch-windows',
                    'switch-windows-backward',
                    'switch-applications',
                    'switch-applications-backward',
                ]) {
                    this.custom(name, common, wm._startSwitcher.bind(wm), (_d, _w, e, b) => {
                        if (!(e.get_state() & alt)) return false;
                        this.switch(b.is_reversed());
                    });
                }
        }
        const key = data.menu ? 'Menu' : data.panel;
        const changed = key !== this.panel;
        this.panel = key;
        if (!key) {
            if (changed && this.ownsFocus()) global.stage.set_key_focus(null);
            this.tabActive = false;
            return;
        }
        // The outgoing surface still belongs to Smooth during its crossfade.
        // Move focus before that surface is destroyed and triggers dismissal.
        if (changed) this.focus(0);
        if (key === 'Switcher' && this.tabActive && !(global.get_pointer()[2] & alt)) this.accept();
    }
    switch(backward) {
        if (this.tabActive) this.shell.send({ op: 'key', key: backward ? 'previous' : 'next' });
        else {
            this.tabActive = true;
            this.open('switcher', { toggle: false, backward });
        }
    }
    accept() {
        if (!this.tabActive) return;
        this.tabActive = false;
        this.shell.send({ op: 'key', key: 'enter' });
    }
    ownsFocus() {
        const focus = global.stage.get_key_focus();
        return focus && [...this.shell.planes.values()].some((p) => p.root.contains(focus));
    }
    focus(step) {
        const buttons = [];
        const add = (a) => {
            if (a instanceof St.Button || a instanceof St.Entry) {
                if (a.can_focus) buttons.push(a);
                return;
            }
            for (const child of a.get_children()) add(child);
        };
        for (const p of this.shell.planes.values())
            for (const v of p.views.values()) {
                if (v.layer.island || v.slot === 'Preview' || (v.slot === 'Menu') !== !!this.shell.data.menu)
                    continue;
                add(v.surface);
                for (const e of v.editors.values()) buttons.push(e);
            }
        // A read-only panel (for example CPU) still needs a focus owner
        // so clicking the previously active Wayland client can dismiss it.
        if (!buttons.length) {
            for (const p of this.shell.planes.values())
                for (const v of p.views.values())
                    if (!v.layer.island && v.slot !== 'Preview') {
                        v.content.grab_key_focus();
                        return;
                    }
            return;
        }
        const focus = global.stage.get_key_focus();
        const i = buttons.findIndex((b) => b === focus || (focus && b.contains(focus)));
        // Keep focus if the new surface already focused an editor or button.
        if (!step && i >= 0) return;
        const active = buttons.findIndex((b) => b.smooth?.s.role === 'radio' && b.smooth.s.on);
        const tray = this.panel === 'Quick(Tray)' ? buttons.findIndex((b) => b.smooth?.s.tray != null) : -1;
        buttons[
            step && i >= 0
                ? (i + step + buttons.length) % buttons.length
                : tray >= 0
                  ? tray
                  : Math.max(0, active)
        ].grab_key_focus();
    }
    event(e) {
        const type = e.type(),
            key = e.get_key_symbol(),
            state = e.get_state();
        if (type === Clutter.EventType.KEY_RELEASE) {
            if (this.tabActive && [Clutter.KEY_Alt_L, Clutter.KEY_Alt_R].includes(key)) {
                this.accept();
                return true;
            }
            return false;
        }
        if (!this.ownsFocus()) return false;
        if (!this.panel) {
            if (key === Clutter.KEY_Escape) {
                global.stage.set_key_focus(null);
                return true;
            }
            return false;
        }
        const edit = global.stage.get_key_focus() instanceof Clutter.Text;
        const send = (k) => this.shell.send({ op: 'key', key: k, ctrl: !!(state & ctrl) });
        if (key === Clutter.KEY_Tab || key === Clutter.KEY_ISO_Left_Tab) {
            if (this.panel === 'Switcher') send(state & shift ? 'previous' : 'next');
            else if (this.panel === 'Clips' && state & ctrl) send('sort');
            else this.focus(state & shift ? -1 : 1);
            return true;
        }
        const arrows = {
            [Clutter.KEY_Up]: 'up',
            [Clutter.KEY_Down]: 'down',
            [Clutter.KEY_Left]: 'left',
            [Clutter.KEY_Right]: 'right',
            [Clutter.KEY_Page_Up]: 'pageup',
            [Clutter.KEY_Page_Down]: 'pagedown',
        };
        const dir = arrows[key];
        const focus = global.stage.get_key_focus()?.smooth;
        if (dir && state & ctrl && focus?.s.tile) {
            this.shell.send({
                op: 'startDrop',
                key: focus.view.layer.key,
                id: focus.s.id,
                step: ['up', 'left'].includes(dir) ? -1 : 1,
            });
            return true;
        }
        if (dir) {
            if (edit && [Clutter.KEY_Left, Clutter.KEY_Right].includes(key) && this.panel !== 'Switcher')
                return false;
            if (edit && ['Switcher', 'Clips', 'Start'].includes(this.panel)) send(dir);
            else if (!edit && global.stage.get_key_focus()?.smooth?.s.role !== 'slider')
                this.focus(['up', 'left', 'pageup'].includes(dir) ? -1 : 1);
            else return false;
            return true;
        }
        if (this.panel === 'Switcher' && key >= Clutter.KEY_1 && key <= Clutter.KEY_9) {
            send(String(key - Clutter.KEY_0));
            return true;
        }
        if (this.panel === 'Switcher' && key === Clutter.KEY_w && state & ctrl) {
            send('delete');
            return true;
        }
        if (key === Clutter.KEY_Delete && ['Switcher', 'Clips'].includes(this.panel)) {
            send('delete');
            return true;
        }
        if (key === Clutter.KEY_p && state & ctrl && this.panel === 'Clips') {
            send('pin');
            return true;
        }
        if ([Clutter.KEY_Return, Clutter.KEY_KP_Enter].includes(key) && state & ctrl && edit) {
            send('enter');
            return true;
        }
        return false;
    }
    reset() {
        for (const undo of this.undo.splice(0).reverse()) undo();
        for (const id of this.grabs.keys()) global.display.ungrab_accelerator(id);
        this.grabs.clear();
    }
    destroy() {
        global.display.disconnectObject(this);
        this.reset();
    }
}
