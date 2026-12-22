// Resources Library, abort-on-property-read/write and abort-current-script.
// Preserve existing descriptors and follow late definitions of missing parents.
function zephiumAbortProperty(chain, mode, text, url) {
    if (!chain || chain.length > 512) return;
    const path = chain.split('.');
    if (path.length > 16 || path.some(part => !part || ['__proto__', 'constructor'].includes(part))) return;
    const content = zephiumGuard(text), source = zephiumGuard(url);
    if (!content || !source) return;
    const shouldAbort = operation => {
        if (mode !== 'script') return operation === mode;
        const script = document.currentScript;
        if (!script || !source(script.src || '')) return false;
        if (!text) return true;
        const child = script.firstChild;
        return child?.nodeType === 3 && !child.nextSibling && child.length <= 262144 && content(child.data);
    };
    const install = (object, index) => {
        if (!object || !['object', 'function'].includes(typeof object)) return;
        const key = path[index], leaf = index === path.length - 1;
        const old = Object.getOwnPropertyDescriptor(object, key);
        if (!leaf && object[key] != null) { install(object[key], index + 1); return; }
        if (old && !old.configurable) return;
        let value = old?.get ? undefined : object[key];
        Object.defineProperty(object, key, {
            configurable: true, enumerable: old?.enumerable ?? true,
            get() {
                if (leaf && shouldAbort('read')) throw new ReferenceError();
                return old?.get ? Reflect.apply(old.get, this, []) : value;
            },
            set(next) {
                if (leaf && shouldAbort('write')) throw new ReferenceError();
                if (leaf && mode === 'read') return;
                if (old?.set) Reflect.apply(old.set, this, [next]);
                else if (old?.writable !== false && !old?.get) value = next;
                if (!leaf) install(next, index + 1);
            },
        });
    };
    install(self, 0);
}
