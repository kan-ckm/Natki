import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Pango from 'gi://Pango';
import Shell from 'gi://Shell';
import St from 'gi://St';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';

const MPRIS_BUS = 'org.mpris.MediaPlayer2.natki';
const MPRIS_PATH = '/org/mpris/MediaPlayer2';
const MPRIS_ROOT_IFACE = 'org.mpris.MediaPlayer2';
const MPRIS_PLAYER_IFACE = 'org.mpris.MediaPlayer2.Player';

const SNI_PREFIX = 'org.kde.StatusNotifierItem-';
const SNI_PATH = '/StatusNotifierItem';
const SNI_IFACE = 'org.kde.StatusNotifierItem';
const MENU_PATH = '/MenuBar';
const MENU_IFACE = 'com.canonical.dbusmenu';
const WATCHER_BUS = 'org.kde.StatusNotifierWatcher';
const WATCHER_PATH = '/StatusNotifierWatcher';
const WATCHER_IFACE = 'org.kde.StatusNotifierWatcher';

const VOLUME_STEP = 0.05;

function dbusCall(dest, path, iface, method, params = null, replyType = null) {
    return new Promise((resolve, reject) => {
        Gio.DBus.session.call(
            dest,
            path,
            iface,
            method,
            params,
            replyType ? GLib.VariantType.new(replyType) : null,
            Gio.DBusCallFlags.NONE,
            3000,
            null,
            (conn, res) => {
                try {
                    resolve(conn.call_finish(res));
                } catch (e) {
                    reject(e);
                }
            }
        );
    });
}

function truncateText(text, maxChars) {
    const clean = (text ?? '').trim();
    if (!clean)
        return '';
    const chars = Array.from(clean);
    if (chars.length <= maxChars)
        return clean;
    return `${chars.slice(0, maxChars - 1).join('').trimEnd()}…`;
}

const NatkiPanelPill = GObject.registerClass(
class NatkiPanelPill extends PanelMenu.Button {
    _init(extPath) {
        // a right click opens the menu with quit, and a left click on a pill button runs it straight away
        super._init(0.5, 'Natki', false);
        this.visible = false;
        this.add_style_class_name('natki-panel-pill');

        // the panel button's own click gesture goes, so each button inside answers a single click
        this._clickGesture?.set_enabled(false);

        this._extPath = extPath;
        this._destroyed = false;
        this._mprisOwner = null;
        this._sniDest = null;
        this._menuSignalIds = [];
        this._mprisPropsSub = 0;
        this._dbusSub = 0;
        this._watcherSub = 0;

        this._state = {
            playing: false,
            hasTrack: false,
            title: '',
            canNext: false,
            canPrev: false,
            canControl: false,
            volume: 1.0,
            menuIds: {
                hide: null,
                show: null,
                play: null,
                next: null,
                prev: null,
                quit: null,
            },
        };

        this._buildUi();
        this._buildMenu();
        this._startDbus();
    }

    _loadIcon(name) {
        return Gio.icon_new_for_string(`${this._extPath}/icons/${name}.svg`);
    }

    _buildUi() {
        this._box = new St.BoxLayout({
            style_class: 'natki-panel-box',
            y_align: Clutter.ActorAlign.CENTER,
        });
        this.add_child(this._box);

        this._playGicon = this._loadIcon('play-symbolic');
        this._pauseGicon = this._loadIcon('pause-symbolic');

        this._logoIcon = new St.Icon({
            gicon: this._loadIcon('natki-symbolic'),
            style_class: 'system-status-icon',
            icon_size: 15,
        });
        this._trackLabel = new St.Label({
            style_class: 'natki-track-label',
            y_align: Clutter.ActorAlign.CENTER,
            visible: false,
        });
        this._trackLabel.clutter_text.ellipsize = Pango.EllipsizeMode.END;

        const logoContent = new St.BoxLayout({
            style_class: 'natki-logo-content',
            y_align: Clutter.ActorAlign.CENTER,
        });
        logoContent.add_child(this._logoIcon);
        logoContent.add_child(this._trackLabel);

        this._logoBtn = this._makeButton(logoContent, 'Show or hide Natki', 'natki-logo-btn');
        this._logoBtn.connect('clicked', () => this._toggleWindow());

        this._prevIcon = new St.Icon({
            gicon: this._loadIcon('prev-symbolic'),
            style_class: 'system-status-icon',
            icon_size: 14,
        });
        this._prevBtn = this._makeButton(this._prevIcon, 'Previous track');
        this._prevBtn.connect('clicked', () => {
            if (this._state.canControl && this._state.canPrev)
                this._sendPrev();
        });

        this._playIcon = new St.Icon({
            gicon: this._playGicon,
            style_class: 'system-status-icon',
            icon_size: 14,
        });
        this._playBtn = this._makeButton(this._playIcon, 'Play or pause');
        this._playBtn.connect('clicked', () => {
            if (this._state.canControl && this._state.hasTrack)
                this._sendPlayPause();
        });

        this._nextIcon = new St.Icon({
            gicon: this._loadIcon('next-symbolic'),
            style_class: 'system-status-icon',
            icon_size: 14,
        });
        this._nextBtn = this._makeButton(this._nextIcon, 'Next track');
        this._nextBtn.connect('clicked', () => {
            if (this._state.canControl && this._state.canNext)
                this._sendNext();
        });

        this._box.add_child(this._logoBtn);
        this._box.add_child(this._prevBtn);
        this._box.add_child(this._playBtn);
        this._box.add_child(this._nextBtn);

        this.connect('scroll-event', (_actor, event) => this._onScroll(event));
    }

    _makeButton(child, accessibleName, extraClass = '') {
        const btn = new St.Button({
            style_class: extraClass ? `natki-panel-btn ${extraClass}` : 'natki-panel-btn',
            reactive: true,
            can_focus: true,
            track_hover: true,
            accessible_name: accessibleName,
            child,
        });
        btn.connect('button-press-event', (_actor, event) => {
            const button = event.get_button();
            if (button === Clutter.BUTTON_SECONDARY) {
                this.menu.toggle();
                return Clutter.EVENT_STOP;
            }
            if (button === Clutter.BUTTON_MIDDLE) {
                if (this._state.canControl && this._state.hasTrack)
                    this._sendPlayPause();
                return Clutter.EVENT_STOP;
            }
            return Clutter.EVENT_PROPAGATE;
        });
        return btn;
    }

    _buildMenu() {
        this._quitItem = new PopupMenu.PopupMenuItem('Quit Natki');
        this._quitItem.connect('activate', () => this._sendQuit().catch(() => {}));
        this.menu.addMenuItem(this._quitItem);
    }

    _startDbus() {
        const bus = Gio.DBus.session;
        this._dbusSub = bus.signal_subscribe(
            'org.freedesktop.DBus',
            'org.freedesktop.DBus',
            'NameOwnerChanged',
            '/org/freedesktop/DBus',
            null,
            Gio.DBusSignalFlags.NONE,
            (_conn, _sender, _path, _iface, _signal, params) => {
                const [name, _oldOwner, newOwner] = params.deepUnpack();
                if (name === MPRIS_BUS)
                    this._onMprisOwner(newOwner || null);
                else if (name === this._sniDest && !newOwner) {
                    this._setSniDest(null);
                    this._syncVisibility();
                } else if (name.startsWith(SNI_PREFIX) || name === WATCHER_BUS)
                    this._probeSni().catch(() => {});
            }
        );

        this._watcherSub = bus.signal_subscribe(
            WATCHER_BUS,
            WATCHER_IFACE,
            null,
            WATCHER_PATH,
            null,
            Gio.DBusSignalFlags.NONE,
            () => {
                this._probeSni().catch(() => {});
            }
        );

        this._mprisPropsSub = bus.signal_subscribe(
            MPRIS_BUS,
            'org.freedesktop.DBus.Properties',
            'PropertiesChanged',
            MPRIS_PATH,
            MPRIS_PLAYER_IFACE,
            Gio.DBusSignalFlags.NONE,
            () => {
                this._refreshMpris().catch(() => {});
            }
        );

        this._probeAll().catch(() => {});
    }

    async _probeAll() {
        try {
            const res = await dbusCall(
                'org.freedesktop.DBus',
                '/org/freedesktop/DBus',
                'org.freedesktop.DBus',
                'GetNameOwner',
                GLib.Variant.new('(s)', [MPRIS_BUS]),
                '(s)'
            );
            this._onMprisOwner(res.deepUnpack()[0]);
        } catch {
            this._onMprisOwner(null);
        }
        await this._probeSni();
    }

    _onMprisOwner(owner) {
        if (this._destroyed)
            return;
        this._mprisOwner = owner;
        if (owner)
            this._refreshMpris().catch(() => {});
        else
            this._syncVisibility();
    }

    async _probeSni() {
        if (this._destroyed)
            return;
        let found = null;
        try {
            const res = await dbusCall(
                'org.freedesktop.DBus',
                '/org/freedesktop/DBus',
                'org.freedesktop.DBus',
                'ListNames',
                null,
                '(as)'
            );
            const [names] = res.deepUnpack();
            for (const name of names) {
                if (!name.startsWith(SNI_PREFIX))
                    continue;
                try {
                    const idRes = await dbusCall(
                        name,
                        SNI_PATH,
                        'org.freedesktop.DBus.Properties',
                        'Get',
                        GLib.Variant.new('(ss)', [SNI_IFACE, 'Id']),
                        '(v)'
                    );
                    if (idRes.deepUnpack()[0].deepUnpack() === 'natki') {
                        found = name;
                        break;
                    }
                } catch {
                    // some other app's tray icon, not ours
                }
            }
        } catch {
            // d-bus can fail while apps come and go, the next name change probes again
        }

        if (this._destroyed)
            return;
        if (found !== this._sniDest) {
            this._setSniDest(found);
        } else if (found && !this._mprisOwner) {
            await this._refreshTrayMenu();
        }
        this._syncVisibility();
    }

    _setSniDest(dest) {
        const bus = Gio.DBus.session;
        for (const mid of this._menuSignalIds)
            bus.signal_unsubscribe(mid);
        this._menuSignalIds = [];
        this._sniDest = dest;
        if (!dest) {
            this._state.menuIds = {hide: null, show: null, play: null, next: null, prev: null, quit: null};
            return;
        }
        this._menuSignalIds.push(
            bus.signal_subscribe(
                dest,
                MENU_IFACE,
                'LayoutUpdated',
                MENU_PATH,
                null,
                Gio.DBusSignalFlags.NONE,
                () => {
                    this._refreshTrayMenu().catch(() => {});
                }
            ),
            bus.signal_subscribe(
                dest,
                MENU_IFACE,
                'ItemsPropertiesUpdated',
                MENU_PATH,
                null,
                Gio.DBusSignalFlags.NONE,
                () => {
                    this._refreshTrayMenu().catch(() => {});
                }
            )
        );
        this._refreshTrayMenu().catch(() => {});
    }

    async _refreshMpris() {
        if (!this._mprisOwner || this._destroyed)
            return;
        try {
            const res = await dbusCall(
                MPRIS_BUS,
                MPRIS_PATH,
                'org.freedesktop.DBus.Properties',
                'GetAll',
                GLib.Variant.new('(s)', [MPRIS_PLAYER_IFACE]),
                '(a{sv})'
            );
            const props = res.deepUnpack()[0];
            const status = props.PlaybackStatus?.deepUnpack?.() ?? 'Stopped';
            const meta = props.Metadata?.deepUnpack?.() ?? {};
            const titleRaw = meta['xesam:title']?.deepUnpack?.() ?? '';
            this._state.playing = status === 'Playing';
            this._state.hasTrack = status !== 'Stopped' || !!titleRaw;
            this._state.title = titleRaw;
            this._state.canNext = !!props.CanGoNext?.deepUnpack?.();
            this._state.canPrev = !!props.CanGoPrevious?.deepUnpack?.();
            this._state.canControl = !!props.CanControl?.deepUnpack?.();
            const vol = props.Volume?.deepUnpack?.();
            if (typeof vol === 'number')
                this._state.volume = vol;
            this._applyState();
        } catch {
            // mpris can vanish while natki quits
        }
    }

    async _refreshTrayMenu() {
        if (!this._sniDest || this._destroyed)
            return;
        try {
            const res = await dbusCall(
                this._sniDest,
                MENU_PATH,
                MENU_IFACE,
                'GetLayout',
                GLib.Variant.new('(iias)', [0, -1, ['label', 'enabled']]),
                '(u(ia{sv}av))'
            );
            const [_rev, root] = res.deepUnpack();
            const ids = {hide: null, show: null, play: null, next: null, prev: null, quit: null};
            let trackTitle = '';
            let playEnabled = false;
            let isPlaying = false;
            let nextEnabled = false;
            let prevEnabled = false;

            const visit = (raw) => {
                let node = raw;
                while (node instanceof GLib.Variant)
                    node = node.deepUnpack();
                if (!Array.isArray(node) || node.length < 3)
                    return;
                const [id, rawProps, children] = node;
                const labelRaw = rawProps?.label?.deepUnpack?.() ?? rawProps?.label ?? '';
                const label = String(labelRaw).replace(/__/g, '_');
                const enabledRaw = rawProps?.enabled?.deepUnpack?.() ?? rawProps?.enabled;
                const enabled = enabledRaw === undefined ? true : !!enabledRaw;
                if (label === 'Hide Natki')
                    ids.hide = id;
                else if (label === 'Show Natki')
                    ids.show = id;
                else if (label === 'Play' || label === 'Pause') {
                    ids.play = id;
                    playEnabled = enabled;
                    isPlaying = label === 'Pause';
                } else if (label === 'Next') {
                    ids.next = id;
                    nextEnabled = enabled;
                } else if (label === 'Previous') {
                    ids.prev = id;
                    prevEnabled = enabled;
                } else if (label === 'Quit') {
                    ids.quit = id;
                } else if (id > 0 && !enabled && label) {
                    trackTitle = label.split(' — ')[0];
                }
                for (const child of (children ?? []))
                    visit(child);
            };
            visit(root);
            this._state.menuIds = ids;

            if (!this._mprisOwner) {
                this._state.playing = isPlaying;
                this._state.title = trackTitle;
                this._state.hasTrack = !!trackTitle || playEnabled;
                this._state.canControl = true;
                this._state.canNext = nextEnabled;
                this._state.canPrev = prevEnabled;
                this._applyState();
            }
        } catch {
            // the tray menu can vanish while natki quits
        }
    }

    _syncVisibility() {
        if (this._destroyed)
            return;
        const shouldShow = !!(this._mprisOwner || this._sniDest);
        this.visible = shouldShow;
        if (!shouldShow) {
            this.menu.close();
            this._state.playing = false;
            this._state.hasTrack = false;
            this._state.title = '';
            this._state.canNext = false;
            this._state.canPrev = false;
            this._state.canControl = false;
            this._renderState();
        }
    }

    _applyState() {
        if (this._destroyed)
            return;
        this._renderState();
        this._syncVisibility();
    }

    _renderState() {
        if (this._destroyed)
            return;
        const label = truncateText(this._state.title, 14);
        if (this._state.hasTrack && label) {
            this._trackLabel.set_text(label);
            this._trackLabel.visible = true;
        } else {
            this._trackLabel.set_text('');
            this._trackLabel.visible = false;
        }

        this._playIcon.gicon = this._state.playing
            ? this._pauseGicon
            : this._playGicon;

        this._setBtnDim(this._playBtn, !(this._state.canControl && this._state.hasTrack));
        this._setBtnDim(this._prevBtn, !(this._state.canControl && this._state.canPrev));
        this._setBtnDim(this._nextBtn, !(this._state.canControl && this._state.canNext));
    }

    _setBtnDim(btn, disabled) {
        if (disabled)
            btn.add_style_class_name('natki-btn-disabled');
        else
            btn.remove_style_class_name('natki-btn-disabled');
    }

    _isNatkiWindow(win) {
        if (!win)
            return false;
        const appId = win.get_gtk_application_id?.() ?? '';
        const wmClass = win.get_wm_class?.() ?? '';
        const wmInst = win.get_wm_class_instance?.() ?? '';
        return appId === 'natki'
            || wmClass.toLowerCase() === 'natki'
            || wmInst.toLowerCase() === 'natki';
    }

    _findNatkiWindow() {
        const app = Shell.AppSystem.get_default().lookup_app('natki.desktop');
        if (app) {
            const wins = app.get_windows();
            if (wins.length > 0)
                return wins[0];
        }
        for (const actor of global.get_window_actors()) {
            const win = actor.meta_window;
            if (this._isNatkiWindow(win))
                return win;
        }
        return null;
    }

    _isWindowVisible(win) {
        if (!win || win.minimized || win.is_hidden?.())
            return false;
        const activeWs = global.workspace_manager?.get_active_workspace?.();
        if (activeWs && win.located_on_workspace && !win.located_on_workspace(activeWs))
            return false;
        return true;
    }

    async _tryMenuId(key) {
        if (!this._sniDest)
            return false;
        const id = this._state.menuIds[key];
        if (id !== null) {
            try {
                await this._clickMenuId(id);
                return true;
            } catch {
                await this._refreshTrayMenu();
                const refreshed = this._state.menuIds[key];
                if (refreshed !== null) {
                    try {
                        await this._clickMenuId(refreshed);
                        return true;
                    } catch {
                        // the caller falls back to activating the tray icon
                    }
                }
            }
        }
        return false;
    }

    async _triggerMenuOrActivate(key) {
        if (!this._sniDest)
            return false;
        if (await this._tryMenuId(key))
            return true;
        try {
            await dbusCall(
                this._sniDest,
                SNI_PATH,
                SNI_IFACE,
                'Activate',
                GLib.Variant.new('(ii)', [0, 0])
            );
            return true;
        } catch {
            return false;
        }
    }

    async _hideWindow() {
        if (await this._triggerMenuOrActivate('hide'))
            return;
        const win = this._findNatkiWindow();
        if (win && !win.minimized)
            win.minimize();
    }

    async _showWindow() {
        const win = this._findNatkiWindow();
        if (win && !win.is_hidden?.()) {
            Main.activateWindow(win);
            return;
        }
        if (await this._triggerMenuOrActivate('show'))
            return;
        if (this._mprisOwner)
            dbusCall(MPRIS_BUS, MPRIS_PATH, MPRIS_ROOT_IFACE, 'Raise').catch(() => {});
    }

    _toggleWindow() {
        const win = this._findNatkiWindow();
        if (this._isWindowVisible(win))
            this._hideWindow().catch(() => {});
        else
            this._showWindow().catch(() => {});
    }

    _clickMenuId(id) {
        if (!this._sniDest || id === null)
            return Promise.resolve();
        return dbusCall(
            this._sniDest,
            MENU_PATH,
            MENU_IFACE,
            'Event',
            GLib.Variant.new('(isvu)', [id, 'clicked', GLib.Variant.new_string(''), 0])
        );
    }

    _sendPlayPause() {
        if (this._mprisOwner) {
            dbusCall(MPRIS_BUS, MPRIS_PATH, MPRIS_PLAYER_IFACE, 'PlayPause').catch(() => {});
            return;
        }
        this._clickMenuId(this._state.menuIds.play).catch(() => {});
    }

    _sendNext() {
        if (this._mprisOwner) {
            dbusCall(MPRIS_BUS, MPRIS_PATH, MPRIS_PLAYER_IFACE, 'Next').catch(() => {});
            return;
        }
        this._clickMenuId(this._state.menuIds.next).catch(() => {});
    }

    _sendPrev() {
        if (this._mprisOwner) {
            dbusCall(MPRIS_BUS, MPRIS_PATH, MPRIS_PLAYER_IFACE, 'Previous').catch(() => {});
            return;
        }
        this._clickMenuId(this._state.menuIds.prev).catch(() => {});
    }

    async _sendQuit() {
        if (await this._tryMenuId('quit'))
            return;
        if (this._mprisOwner)
            dbusCall(MPRIS_BUS, MPRIS_PATH, MPRIS_ROOT_IFACE, 'Quit').catch(() => {});
    }

    _onScroll(event) {
        if (!this._mprisOwner || !this._state.canControl)
            return Clutter.EVENT_PROPAGATE;
        let delta = 0;
        const dir = event.get_scroll_direction();
        if (dir === Clutter.ScrollDirection.UP)
            delta = VOLUME_STEP;
        else if (dir === Clutter.ScrollDirection.DOWN)
            delta = -VOLUME_STEP;
        else if (dir === Clutter.ScrollDirection.SMOOTH) {
            const [_dx, dy] = event.get_scroll_delta();
            if (Math.abs(dy) > 0.05)
                delta = dy < 0 ? VOLUME_STEP : -VOLUME_STEP;
        }
        if (delta === 0)
            return Clutter.EVENT_PROPAGATE;

        const nextVol = Math.max(0.0, Math.min(1.0, this._state.volume + delta));
        this._state.volume = nextVol;
        dbusCall(
            MPRIS_BUS,
            MPRIS_PATH,
            'org.freedesktop.DBus.Properties',
            'Set',
            GLib.Variant.new('(ssv)', [MPRIS_PLAYER_IFACE, 'Volume', GLib.Variant.new_double(nextVol)])
        ).catch(() => {});
        return Clutter.EVENT_STOP;
    }

    destroy() {
        this._destroyed = true;
        const bus = Gio.DBus.session;
        if (this._dbusSub)
            bus.signal_unsubscribe(this._dbusSub);
        if (this._watcherSub)
            bus.signal_unsubscribe(this._watcherSub);
        if (this._mprisPropsSub)
            bus.signal_unsubscribe(this._mprisPropsSub);
        for (const mid of this._menuSignalIds)
            bus.signal_unsubscribe(mid);
        this._dbusSub = 0;
        this._watcherSub = 0;
        this._mprisPropsSub = 0;
        this._menuSignalIds = [];
        super.destroy();
    }
});

export default class NatkiTopBarExtension extends Extension {
    enable() {
        this._indicator = new NatkiPanelPill(this.path);
        Main.panel.addToStatusArea(this.uuid, this._indicator, 1, 'right');
    }

    disable() {
        this._indicator?.destroy();
        this._indicator = null;
    }
}
