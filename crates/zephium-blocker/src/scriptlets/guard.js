// Pattern subset for document-start hooks. No repetitions or nested groups.
function zephiumGuard(raw = '') {
    const negate = raw.startsWith('!');
    const value = negate ? raw.slice(1) : raw;
    if (value.length > 1024) return null;
    const literal = /^\/(.+)\/([gims]*)$/.exec(value);
    if (!literal) return text => text.length <= 262144 && text.includes(value) !== negate;
    const syntax = literal[1].replace(/\\./g, '');
    if (/[()*+?{}]/.test(syntax) || syntax.split('|').length > 32 || /\\[1-9]/.test(literal[1])) return null;
    try {
        const re = new RegExp(literal[1], literal[2].replace('g', ''));
        return text => text.length <= 262144 && re.test(text) !== negate;
    } catch { return null; }
}
