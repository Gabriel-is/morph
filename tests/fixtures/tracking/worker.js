// Runs as a shared worker and as a service worker: reports to a tracker, then
// to its own site so the test knows the worker really ran.
fetch(`https://www.google-analytics.com/g/collect${location.search}`, { mode: 'no-cors' })
  .catch(() => {})
  .finally(() => fetch(`/content/main.js${location.search}`));
new WebSocket(`wss://www.google-analytics.com/live${location.search}`);
new WebSocket(`wss://${location.hostname}/live${location.search}`);
