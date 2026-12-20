// Implements json-prune-fetch-response from uBlock Origin's wiki, Resources Library: "json-prune-fetch-response.js".
function zephiumJsonPruneFetchResponse(removeList = '', requireList = '', ...options) {
    if (removeList === '' || typeof fetch !== 'function') {
        return;
    }
    const prune = zephiumJsonPruner(removeList, requireList);
    const matches = zephiumRequestMatcher(options);
    const { parse, stringify } = JSON;
    const method = (text) => {
        const upper = text.toUpperCase();
        return ['DELETE', 'GET', 'HEAD', 'OPTIONS', 'POST', 'PUT'].includes(upper) ? upper : text;
    };
    const details = (resource, init) => {
        const request = typeof Request === 'function' && resource instanceof Request ? resource : null;
        const found = { url: request !== null ? request.url : String(resource), method: 'GET' };
        const source = Object.assign({}, request !== null ? { method: request.method, mode: request.mode, credentials: request.credentials } : {}, init);
        for (const [name, value] of Object.entries(source)) {
            if (typeof value === 'string') {
                found[name] = name === 'method' ? method(value) : value;
            }
        }
        return found;
    };
    window.fetch = new Proxy(fetch, {
        apply(target, self, args) {
            const matched = matches(details(args[0], args[1]));
            const pending = Reflect.apply(target, self, args);
            if (!matched) {
                return pending;
            }
            return pending.then((response) => response.clone().text().then((text) => {
                const result = prune(parse(text));
                if (!result.changed) {
                    return response;
                }
                const edited = new Response(stringify(result.value), {
                    status: response.status,
                    statusText: response.statusText,
                    headers: response.headers,
                });
                for (const name of ['url', 'redirected', 'type']) {
                    Object.defineProperty(edited, name, { value: response[name] });
                }
                return edited;
            }).catch(() => response));
        },
    });
}
