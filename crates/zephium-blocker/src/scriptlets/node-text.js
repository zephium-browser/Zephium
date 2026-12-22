// Resources Library, remove-node-text and trusted-replace-node-text.
// One parser-lifetime observer per frame. Never evaluate a list argument.
function zephiumNodeText(name, needle, replacement, options) {
    if (!name || !needle || !/^(?:script|style|#text|p|h[1-6])$/i.test(name)) return;
    const test = zephiumGuard(needle), conditions = [];
    if (!test) return;
    let left = 256;
    for (let i = 0; i < options.length; i += 2) {
        const key = options[i], value = options[i + 1];
        if (key === 'sedCount' && /^\d+$/.test(value)) left = Math.min(left, Number(value));
        if (['condition', 'includes', 'excludes'].includes(key)) {
            const match = zephiumGuard(value);
            if (!match) return;
            conditions.push(text => match(text) !== (key === 'excludes'));
        }
    }
    const kind = name.toUpperCase();
    let replace;
    if (replacement !== null) {
        // Only fixed data edits in scripts. No arbitrary source from lists.
        const comment = replacement === '//' + needle && !needle.startsWith('/');
        if (kind === 'STYLE' || (kind === 'SCRIPT' &&
            !/^(?:true|false|null|\d{1,8})$/.test(replacement) && replacement !== '' &&
            !comment)) return;
        const literal = /^\/(.+)\/([gims]*)$/.exec(needle);
        const search = literal ? new RegExp(literal[1], literal[2]) : needle;
        replace = text => {
            let count = 0;
            return text.replace(search, match => ++count <= 128 ? (comment ? '//' + match : replacement) : match);
        };
    }
    const edited = new WeakSet();
    let units = 2 * 1024 * 1024;
    const apply = node => {
        if (!left || node.nodeName.toUpperCase() !== kind) return;
        if (kind === '#TEXT' && /^(?:SCRIPT|STYLE)$/i.test(node.parentElement?.nodeName)) return;
        const child = kind === '#TEXT' ? node : node.firstChild;
        if (!child || child.nodeType !== 3 || (child !== node && child.nextSibling) || child.length > 262144) return;
        if (child.length > units || edited.has(child)) return;
        units -= child.length;
        const text = child.data;
        if (!test(text) || !conditions.every(match => match(text))) return;
        const next = replace ? replace(text) : '';
        if (next !== text) { edited.add(child); left--; child.data = next; }
    };
    if (zephiumNodeText.rules) {
        if (zephiumNodeText.rules.length < 32) zephiumNodeText.rules.push(apply);
        return;
    }
    const rules = zephiumNodeText.rules = [apply];
    let remaining = 32768;
    const visit = node => {
        if (node.nodeType === 3 && node.parentElement) {
            for (const edit of rules) edit(node.parentElement);
        }
        for (const edit of rules) edit(node);
    };
    const observer = new MutationObserver(records => {
        let budget = 1024;
        for (const record of records) {
            if (--budget <= 0) break;
            for (const node of record.addedNodes) {
                if (--remaining <= 0) { stop(); return; }
                if (--budget <= 0) return;
                visit(node);
            }
        }
    });
    const stop = () => {
        observer.disconnect();
        rules.length = 0;
        clearTimeout(timeout);
    };
    const timeout = setTimeout(stop, 15000);
    observer.observe(document, { childList: true, subtree: true });
    document.addEventListener('DOMContentLoaded', stop, { once: true });
    self.addEventListener('pagehide', stop, { once: true });
}
