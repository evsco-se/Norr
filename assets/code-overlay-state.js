// Keep the repeated check while a user answers a GUI small.
(origin, token, op) => {
  if (window !== top || location.origin !== origin) return {ok: false, error: 'Sidan ändrades.'};
  const overlays = document[Symbol.for('norr.webbskript.overlays')];
  const current = overlays?.get(token);
  if (op === 'poll' && current?.host?.isConnected) return {ok: true, value: null};
  current?.dispose?.();
  overlays?.delete(token);
  const closed = {button: null, input: '', values: {}};
  return {ok: true, value: op === 'poll' ? current?.result ?? closed : true};
}
