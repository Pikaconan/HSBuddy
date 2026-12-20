// Subscribe before the first read. Events arriving during an IPC read always
// win, including when React remounts an effect in development StrictMode.
export function subscribeGame<T>(
  listen: (receive: (value: T) => void) => Promise<() => void>,
  read: () => Promise<T>,
  apply: (value: T) => void,
) {
  let closed = false;
  let generation = 0;
  const registered = listen((value) => {
    if (closed) return;
    generation++;
    apply(value);
  });
  return {
    async refresh() {
      await registered;
      if (closed) return;
      const request = ++generation;
      const value = await read();
      if (!closed && request === generation) apply(value);
    },
    close() {
      if (closed) return;
      closed = true;
      void registered.then((unlisten) => unlisten()).catch(console.error);
    },
  };
}
