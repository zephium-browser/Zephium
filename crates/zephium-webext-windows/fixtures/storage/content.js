document.documentElement.dataset.zephiumStorageQualifier = 'injected';

if (location.hostname === '127.0.0.1') {
  chrome.runtime.onMessage.addListener((message, sender, reply) => {
    if (sender.id === chrome.runtime.id && message?.op === 'check-hidden-page') {
      reply({path: location.pathname, hidden: document.hidden});
    }
  });
}
