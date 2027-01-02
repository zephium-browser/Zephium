// Shared by the scriptlets that change elements: runs once the page is read, and with "stay" in the third place also whenever it changes.
function zephiumWhenThere(change, when = '') {
    let timer;
    const run = () => { timer = undefined; try { change(); } catch {} };
    const start = () => {
        run();
        if (when.split(/\s+/).includes('stay')) {
            new MutationObserver(() => { timer ??= setTimeout(run, 50); }).observe(document, { childList: true, subtree: true });
        }
    };
    if (/\b(?:asap|loading)\b/.test(when) || document.readyState !== 'loading') start();
    else document.addEventListener('DOMContentLoaded', start, { once: true });
    if (/\bcomplete\b/.test(when)) self.addEventListener('load', run, { once: true });
}
