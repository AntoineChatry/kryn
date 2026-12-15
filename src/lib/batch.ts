/**
 * Sends what is added, one call at a time: what comes during a call is joined and goes
 * with the next one. Calls to the backend that overlap could arrive in another order.
 */
export function batch<T>(join: (a: T, b: T) => T, send: (value: T) => Promise<unknown>): (value: T) => void {
  let waiting: { value: T } | null = null;
  let busy = false;
  const run = async () => {
    busy = true;
    while (waiting) {
      const { value } = waiting;
      waiting = null;
      await send(value).catch(() => {});
    }
    busy = false;
  };
  return (value) => {
    waiting = { value: waiting ? join(waiting.value, value) : value };
    if (!busy) void run();
  };
}
