// Isolated world. Never expose a general page messaging endpoint.
(() => {
    if (location.protocol !== "https:" || !isSecureContext || top !== self) return;
    const channel = webkit.messageHandlers.zephiumNotice;
    let asked = false, remaining = 128;
    document.addEventListener("__zephiumNotice", event => {
        if (!remaining || typeof event.detail !== "string" || event.detail.length > 4096) return;
        let message;
        try { message = JSON.parse(event.detail); } catch { return; }
        if (!Array.isArray(message)) return;
        if (message[0] === "ask") {
            if (asked || !navigator.userActivation.isActive) return;
            asked = true;
        } else if (message[0] !== "show" && message[0] !== "close") return;
        remaining--;
        channel.postMessage(event.detail);
    });
})();
