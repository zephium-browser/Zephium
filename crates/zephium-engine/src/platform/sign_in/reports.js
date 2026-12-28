// A submit and its form disappearing can both arrive before the next wait.
// Keep only that short burst. No polling, binding or page message handler.
let waiting;
const pending = [];
const next = () => new Promise(resolve => {
  if (pending.length) resolve(pending.shift());
  else waiting = resolve;
});
const __zephiumReport = fields => {
  if (!observe) return;
  if (waiting) {
    const deliver = waiting;
    waiting = null;
    deliver(fields);
  } else if (pending.length < 2) {
    pending.push(fields);
  }
};
