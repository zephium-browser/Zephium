// Main document only. A single live object per page, including during bursts.
(() => {
    if (location.protocol !== "https:" || !isSecureContext || top !== self) return;
    const send = (kind, ...args) => document.dispatchEvent(new CustomEvent("__zephiumNotice", {
        detail: JSON.stringify([kind, ...args])
    }));
    let permission = "default", pending, settle, current, next = 0, posted = 0, queued = false;
    const finish = (object) => {
        if (object !== current) return;
        current = undefined;
        queueMicrotask(() => object.dispatchEvent(new Event("close")));
    };
    const handler = (name) => {
        const callbacks = new WeakMap();
        return {
            get() { return callbacks.get(this) ?? null; },
            set(fn) {
                this.removeEventListener(name, callbacks.get(this));
                if (typeof fn === "function") {
                    callbacks.set(this, fn);
                    this.addEventListener(name, fn);
                } else callbacks.delete(this);
            }
        };
    };
    class Notification extends EventTarget {
        static get permission() { return permission; }
        static requestPermission(callback) {
            if (permission === "default" && !pending && navigator.userActivation.isActive) {
                pending = new Promise(resolve => { settle = resolve; });
                send("ask");
                // Let the browser settle its 125-second permission watchdog first.
                setTimeout(() => { if (settle) decide("denied"); }, 130000);
            }
            const result = pending ?? Promise.resolve(permission);
            if (typeof callback === "function") result.then(callback);
            return result;
        }
        constructor(title, options = {}) {
            super();
            if (permission !== "granted") {
                queueMicrotask(() => this.dispatchEvent(new Event("error")));
                return;
            }
            Object.defineProperties(this, {
                title: {value: String(title).slice(0,240).toWellFormed()},
                body: {value: String(options?.body ?? "").slice(0,720).toWellFormed()}
            });
            this.data = options?.data;
            if (current) current.close();
            current = this;
            next++;
            if (!queued) {
                queued = true;
                queueMicrotask(() => {
                    queued = false;
                    if (current) {
                        posted = next;
                        send("show", next, current.title, current.body);
                    }
                });
            }
        }
        close() {
            if (this !== current) return;
            if (next === posted) send("close", next);
            finish(this);
        }
    }
    function decide(value) {
        permission = value;
        settle?.(value);
        settle = pending = undefined;
    }
    for (const name of ["click", "close", "show", "error"])
        Object.defineProperty(Notification.prototype, "on" + name, handler(name));
    Object.defineProperty(window, "__zephiumNoticeResult", {value(id, kind) {
        if (id === 0) { decide(kind); return; }
        if (next !== id || !current) return;
        if (kind === "close") finish(current);
        else current.dispatchEvent(new Event(kind));
    }});
    Object.defineProperty(window, "Notification", {value: Notification, configurable:true});
})();
