// Resources Library, prevent-window-open. No decoy browsing context.
function zephiumPreventOpen(needle = '') {
    const test = zephiumGuard(needle);
    if (!test || typeof self.open !== 'function') return;
    self.open = new Proxy(self.open, {
        apply(target, owner, args) {
            if (args.length <= 8 && args.every(x => typeof x === 'string') && test(args.join(' '))) return null;
            return Reflect.apply(target, owner, args);
        },
    });
}
