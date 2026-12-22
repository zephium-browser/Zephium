// Resources Library, prevent-setTimeout and prevent-setInterval.
function zephiumPreventTimer(name, parts) {
    if (!parts[0] && !parts[1]) return;
    const test = zephiumCallback(parts);
    if (!test) return;
    const raw = parts.length <= 2 ? parts[1] || '' : '';
    const negate = raw.startsWith('!'), delay = raw.slice(+negate);
    if (delay && !/^(?:\d+|\d+-\d*|-\d+)$/.test(delay)) return;
    const [low, high] = delay.split('-');
    const min = Number(low), max = high === '' ? Infinity : Number(high ?? low);
    const source = Function.prototype.toString;
    self[name] = new Proxy(self[name], {
        apply(target, owner, args) {
            const [handler, time = 0] = args;
            if (typeof handler === 'function' || typeof handler === 'string') {
                const text = typeof handler === 'string' ? handler : Reflect.apply(source, handler, []);
                if ((!delay || ((time >= min && time <= max) !== negate)) && test(text)) {
                    if (name === 'setInterval') return 0;
                    args[0] = () => {};
                }
            }
            return Reflect.apply(target, owner, args);
        },
    });
}
