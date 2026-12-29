// Turns the app file this browser has into the next version. sw.js uses it,
// and patch.mjs, which makes the patches and describes how, checks each one
// with it. The result can only be trusted once its SHA-256 matches.
self.applyPatch = function applyPatch(old, patch) {
  let at = 0;
  const number = (part) => {
    let value = 0;
    for (let scale = 1; ; scale *= 128) {
      if (part.at >= part.end) throw new Error("the patch is cut short");
      const byte = patch[part.at++];
      value += (byte & 127) * scale;
      if (byte < 128) return value;
    }
  };
  const head = { at, end: patch.length };
  const size = number(head);
  const lengths = [number(head), number(head), number(head)];
  at = head.at;
  const [copies, changes, added] = lengths.map((length) => ({ at, end: (at += length) }));
  if (at !== patch.length) throw new Error("the patch has the wrong length");

  const out = new Uint8Array(size);
  let from = 0;
  let to = 0;
  while (copies.at < copies.end) {
    const jump = number(copies);
    from += jump % 2 ? -(jump + 1) / 2 : jump / 2;
    const same = number(copies);
    const extra = number(copies);
    out.set(old.subarray(from, from + same), to);
    out.set(patch.subarray(added.at, added.at + extra), to + same);
    from += same;
    to += same + extra;
    added.at += extra;
  }
  to = 0;
  while (changes.at < changes.end) {
    to += number(changes);
    out[to++] += patch[changes.at++];
  }
  return out;
};
