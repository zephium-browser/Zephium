// Shared by the scriptlets that store an answer: the words uBlock Origin's Resources Library allows for set-cookie and set-local-storage-item, without the ones that say yes to what a site asks for. Those are never stored, whatever a list says.
function zephiumAnswer(raw, stored) {
    const text = typeof raw === 'string' ? raw.trim() : '';
    const words = [
        'true', 't', 'false', 'f', 'yes', 'y', 'no', 'n', 'ok', 'on', 'off', 'none', 'done', 'next', 'closed', 'forever',
        'reject', 'rejected', 'deny', 'denied', 'decline', 'declined', 'disallow', 'disapproved', 'disagree', 'notaccepted',
        'disable', 'disabled', 'unchecked', 'forbidden', 'dismiss', 'dismissed', 'hide', 'hidden',
        'essential', 'necessary', 'required', 'mandatory',
    ];
    if (words.includes(text.toLowerCase())) return text;
    if (/^\d{1,5}$/.test(text) && Number(text) <= 32767) return text;
    if (/^["'].*["']$/.test(text) && words.includes(text.slice(1, -1).toLowerCase())) return text;
    if (!stored) return text === '' ? text : null;
    switch (text) {
        case '': case '""': case "''": case 'emptyStr': return '';
        case '[]': case 'emptyArr': return '[]';
        case '{}': case 'emptyObj': return '{}';
        case 'null': case 'undefined': return text;
        default: return null;
    }
}
// The times a trusted rule may name inside what it stores.
function zephiumAnswerTime(raw) {
    const now = new Date();
    return String(raw)
        .replaceAll('$now$', String(now.getTime()))
        .replaceAll('$currentDate$', now.toString())
        .replaceAll('$currentISODate$', now.toISOString());
}
