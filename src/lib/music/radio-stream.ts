type Buffer = Pick<SourceBuffer, "appendBuffer" | "remove" | "updating" | "addEventListener" | "removeEventListener"> & {
  buffered: TimeRanges;
};
type Reader = Pick<ReadableStreamDefaultReader<Uint8Array<ArrayBuffer>>, "read">;

const KEEP_BEHIND_S = 30;
const MAX_AHEAD_S = 90;

function settled(buffer: Buffer): Promise<void> {
  return new Promise((resolve, reject) => {
    const done = () => {
      buffer.removeEventListener("updateend", done);
      buffer.removeEventListener("error", fail);
      resolve();
    };
    const fail = () => {
      buffer.removeEventListener("updateend", done);
      buffer.removeEventListener("error", fail);
      reject(new Error("append_failed"));
    };
    buffer.addEventListener("updateend", done);
    buffer.addEventListener("error", fail);
  });
}

export async function feedRadio(
  reader: Reader,
  buffer: Buffer,
  position: () => number,
  wait: (ms: number) => Promise<void> = (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
): Promise<void> {
  for (;;) {
    const { value, done } = await reader.read();
    if (done) return;
    if (!value.length) continue;
    const appended = settled(buffer);
    buffer.appendBuffer(value);
    await appended;
    const ranges = buffer.buffered;
    if (!ranges.length) continue;
    const oldest = position() - KEEP_BEHIND_S;
    if (oldest - ranges.start(0) > KEEP_BEHIND_S) {
      const removed = settled(buffer);
      buffer.remove(ranges.start(0), oldest);
      await removed;
    }
    while (buffer.buffered.length && buffer.buffered.end(buffer.buffered.length - 1) - position() > MAX_AHEAD_S) {
      await wait(1000);
    }
  }
}

// WHY: Chromium on Windows starts a live MP3 in a plain audio element only after about 1 MB, a full minute at 128 kbps.
export async function openRadioStream(
  el: HTMLAudioElement,
  url: string,
  onEnd: (reason: string) => void,
): Promise<AbortController> {
  const abort = new AbortController();
  const response = await fetch(url, { signal: abort.signal });
  if (!response.ok || !response.body) {
    abort.abort();
    throw new Error(`http_${response.status}`);
  }
  const type = response.headers.get("content-type") ?? "";
  if (typeof MediaSource === "undefined" || !MediaSource.isTypeSupported(type)) {
    abort.abort();
    el.src = url;
    return new AbortController();
  }
  const media = new MediaSource();
  const source = URL.createObjectURL(media);
  const opened = new Promise<void>((resolve) => media.addEventListener("sourceopen", () => resolve(), { once: true }));
  el.src = source;
  await opened;
  URL.revokeObjectURL(source);
  const buffer = media.addSourceBuffer(type);
  buffer.mode = "sequence";
  feedRadio(response.body.getReader(), buffer, () => el.currentTime).then(
    () => abort.signal.aborted || onEnd("ended"),
    () => abort.signal.aborted || onEnd("dropped"),
  );
  return abort;
}
