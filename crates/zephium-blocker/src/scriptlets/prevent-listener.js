// Resources Library, addEventListener-defuser.
function zephiumPreventListener(type = '', ...parts) {
    if (!type && !parts[0]) return;
    const event = zephiumGuard(type), test = zephiumCallback(parts);
    if (!event || !test) return;
    const proto = EventTarget.prototype, source = Function.prototype.toString;
    const at = parts.indexOf('elements'), selector = at > 0 ? parts[at + 1] : '';
    proto.addEventListener = new Proxy(proto.addEventListener, {
        apply(target, owner, args) {
            try {
                const [name, handler] = args;
                if (typeof name === 'string' && event(name) && typeof handler === 'function' &&
                    (!selector || owner.matches(selector)) && test(Reflect.apply(source, handler, []))) return;
            } catch {}
            return Reflect.apply(target, owner, args);
        },
    });
}
