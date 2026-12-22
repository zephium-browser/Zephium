// A comma-delimited callback fragment may arrive split across arguments.
// Never widen it to an empty callback test or a wildcard delay.
function zephiumCallback(parts) {
    if (parts.length > 2 && parts[0] === '' && parts.at(-1) === '!' && parts[1].includes(')')) {
        const fragment = parts.join(',');
        return fn => fn.length <= 65536 && fn.replace(/,\s+/g, ',').includes(fragment);
    }
    return zephiumGuard(parts[0]);
}
