// Implements remove-class (alias rc) from uBlock Origin's wiki, Resources Library: the classes, separated by "|", the elements, by default all that have one, and when.
function zephiumRemoveClass(classes, selector = '', when = '') {
    if (typeof classes !== 'string' || classes === '') return;
    const names = classes.split(/\s*\|\s*/).filter((name) => name !== '');
    const wanted = selector === '' ? names.map((name) => `.${CSS.escape(name)}`).join(',') : selector;
    zephiumWhenThere(() => {
        for (const element of document.querySelectorAll(wanted)) {
            if (names.some((name) => element.classList.contains(name))) element.classList.remove(...names);
        }
    }, when);
}
