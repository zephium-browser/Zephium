// Resources Library, prevent-fetch. Construct a response locally without
// touching the body or consuming the original request on a miss.
function zephiumPreventFetch(conditions = '', directive = '', props = '') {
    if (!conditions || typeof fetch !== 'function') return;
    const tests = conditions.split(/\s+/).map(item => {
        const pair = /^(url|method|mode|credentials|cache|redirect|referrer|integrity|body):(.*)$/.exec(item);
        return [pair?.[1] || 'url', zephiumGuard(pair ? pair[2] : item)];
    });
    if (tests.some(([, test]) => !test)) return;
    const options = props.startsWith('{') ? JSON.parse(props) : { type: props };
    const body = () => {
        if (directive === 'emptyObj') return '{}';
        if (directive === 'emptyArr') return '[]';
        const length = /^length:(\d{1,6})(?:-(\d{1,6}))?$/.exec(directive);
        if (!length && directive !== 'true') return '';
        const min = Number(length?.[1] ?? 10), max = Math.max(min, Number(length?.[2] ?? min));
        const count = Math.min(500000, min + Math.floor(Math.random() * (max - min + 1)));
        const bytes = new Uint8Array(count);
        for (let i = 0; i < count; i++) bytes[i] = 97 + Math.floor(Math.random() * 26);
        return bytes;
    };
    self.fetch = new Proxy(self.fetch, {
        apply(target, owner, args) {
            const [input, init] = args;
            try {
                const request = input instanceof Request ? input : null;
                const url = request?.url ?? String(input);
                const match = tests.every(([key, test]) => {
                    const value = key === 'url' ? url : init?.[key] ?? request?.[key] ?? (key === 'method' ? 'GET' : undefined);
                    return typeof value === 'string' && test(value);
                });
                if (match) {
                    const signal = init?.signal ?? request?.signal;
                    if (signal?.aborted) return Promise.reject(signal.reason);
                    const response = new Response(body(), { statusText: options?.statusText === 'Not Found' ? 'Not Found' : 'OK' });
                    Object.defineProperty(response, 'url', { value: url });
                    if (['basic', 'cors', 'default', 'opaque', 'error'].includes(options?.type)) {
                        Object.defineProperty(response, 'type', { value: options.type });
                    }
                    if (typeof options?.ok === 'boolean') Object.defineProperty(response, 'ok', { value: options.ok });
                    return Promise.resolve(response);
                }
            } catch {}
            return Reflect.apply(target, owner, args);
        },
    });
}
