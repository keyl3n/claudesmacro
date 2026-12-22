// GNOME doesn't tell programs anything about other windows. This extension answers the few questions
// ClaudesMacro has, on the session bus, and only about the window of Sober (the Roblox client).

import Gio from 'gi://Gio';
import Meta from 'gi://Meta';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const PATH = '/org/claudesmacro/Shell';
const INTERFACE = `
<node>
  <interface name="org.claudesmacro.Shell">
    <property name="Version" type="u" access="read"/>
    <method name="Windows"><arg type="s" direction="out"/></method>
    <method name="Activate"><arg type="t" direction="in"/></method>
    <method name="Maximize"><arg type="t" direction="in"/></method>
    <method name="Pointer"><arg type="i" direction="out"/><arg type="i" direction="out"/></method>
  </interface>
</node>`;

const names = w => [w.get_sandboxed_app_id(), w.get_wm_class(), w.get_wm_class_instance(), w.get_gtk_application_id()]
    .filter(n => n);

function isSober(w) {
    return names(w).some(n => n.toLowerCase().includes('sober')) || /^\s*(sober|roblox)\s*$/i.test(w.get_title() ?? '');
}

function soberWindows() {
    return global.get_window_actors().map(a => a.meta_window).filter(w => w && isSober(w));
}

// The content without the title bar. A Wayland window draws its own title bar next to its main
// surface, whose place is the buffer's.
function content(w) {
    const wayland = w.get_client_type() === Meta.WindowClientType.WAYLAND;
    return wayland ? w.get_buffer_rect() : w.frame_rect_to_client_rect(w.get_frame_rect());
}

class Service {
    get Version() {
        return 1;
    }

    Windows() {
        return JSON.stringify(soberWindows().map(w => {
            const r = content(w);
            const onScreen = w.get_workspace() === null || w.located_on_workspace(global.workspace_manager.get_active_workspace());
            return {
                id: w.get_id(),
                class: names(w)[0] ?? '',
                title: w.get_title() ?? '',
                x: r.x, y: r.y, w: r.width, h: r.height,
                fullscreen: w.is_fullscreen(),
                // GNOME 49 replaced get_maximized() (3 = in both directions).
                maximized: w.is_maximized ? w.is_maximized() : w.get_maximized() === 3,
                minimized: w.minimized || !onScreen,
                active: w.has_focus(),
            };
        }));
    }

    Activate(id) {
        const w = soberWindows().find(w => w.get_id() === id);
        if (w)
            Main.activateWindow(w);
    }

    Maximize(id) {
        const w = soberWindows().find(w => w.get_id() === id);
        if (w)
            w.is_maximized ? w.maximize() : w.maximize(3);
    }

    Pointer() {
        const [x, y] = global.get_pointer();
        return [Math.round(x), Math.round(y)];
    }
}

export default class ClaudesMacroExtension extends Extension {
    enable() {
        this._object = Gio.DBusExportedObject.wrapJSObject(INTERFACE, new Service());
        this._object.export(Gio.DBus.session, PATH);
    }

    disable() {
        this._object?.unexport();
        this._object = null;
    }
}
