import assert from 'node:assert/strict';
import fs from 'node:fs';
import { test } from 'node:test';
import vm from 'node:vm';

const read = (name: string) => fs.readFileSync(new URL(`../../extension/${name}`, import.meta.url), 'utf8');
const nothing: any = new Proxy(function () {}, { get: (_, key) => (key === Symbol.toPrimitive ? () => '' : nothing), apply: () => Promise.resolve({}) });

function extension(answer: (url: string) => { ok?: boolean; text?: string }) {
  const asked: { url: string; options: any }[] = [];
  const context: any = vm.createContext({
    chrome: nothing, navigator: { userAgent: 'test' }, URL, AbortController, setTimeout, clearTimeout, console,
    fetch: async (address: unknown, options: any) => {
      const url = String(address);
      asked.push({ url, options });
      const { ok = true, text = '' } = answer(url);
      return { ok, status: ok ? 200 : 500, text: async () => text, json: async () => ({}) };
    }
  });
  context.importScripts = (name: string) => vm.runInContext(read(name), context);
  vm.runInContext(read('background.js'), context);
  return { context, asked: () => asked.filter((a) => a.url.includes('youtube.com')) };
}

const format = (height: number, codecs: string, size: number, more = {}) => ({ height, mimeType: `video/mp4; codecs="${codecs}"`, contentLength: String(size), bitrate: 8000, fps: 30, ...more });
const sound = (codecs: string, size: number, more = {}) => ({ mimeType: `audio/mp4; codecs="${codecs}"`, contentLength: String(size), averageBitrate: size, ...more });
const player = {
  videoDetails: { lengthSeconds: '100', title: 'a "quoted" } title \\' },
  streamingData: {
    adaptiveFormats: [
      format(2160, 'vp9', 200000), format(2160, 'vp9.2', 900000, { qualityLabel: '2160p HDR' }),
      format(1080, 'avc1.640028', 30000), format(1080, 'avc1.64002a', 50000, { fps: 60 }), format(1080, 'av01.0', 20000, { fps: 60 }),
      { height: 720, mimeType: 'video/mp4; codecs="avc1"', averageBitrate: 800, approxDurationMs: '100000' },
      sound('mp4a.40.2', 1000), sound('mp4a.40.2', 5000, { audioTrack: { audioIsDefault: false } }), sound('mp4a.40.2', 4000, { isDrc: true }), sound('mp4a.40.2', 9000, { audioChannels: 6 }), sound('opus', 1100)
    ]
  }
};
const page = (data: unknown) => `<script>var ytInitialPlayerResponse = ${JSON.stringify(data)};var meta = {};</script>`;
const plain = (value: unknown) => JSON.parse(JSON.stringify(value));

test('the YouTube page tells the size of every quality', async () => {
  const { context, asked } = extension(() => ({ text: page(player) }));
  const info = plain(await context.readPageSizes('https://www.youtube.com/shorts/aqz-KE-bpKQ'));
  assert.deepEqual(info.sizes.best, { size: 201000, exact: true });
  assert.deepEqual(info.sizes['4320'], info.sizes.best);
  assert.deepEqual(info.sizes['1080'], { size: 51000, exact: true });
  assert.deepEqual(info.sizes['720'], { size: 11000, exact: false });
  assert.deepEqual(info.sizes['144'], info.sizes['720']);
  assert.deepEqual(info.sizes['audio-m4a'], { size: 1000, exact: true });
  assert.equal(info.sizes['audio-opus'].size, 1100);
  assert.deepEqual(info.heights, [2160, 1080, 720]);
  assert.deepEqual([info.h264Height, info.sizes['best-h264']], [1080, info.sizes['1080']]);
  const names = ['best', 'best-h264', 6480, 4320, 2880, 2160, 1440, 1080, 720, 480, 360, 240, 144, ...['mp3', 'm4a', 'aac', 'opus', 'vorbis', 'flac', 'wav', 'alac'].map((f) => `audio-${f}`)].map(String);
  assert.deepEqual(Object.keys(info.sizes).sort(), names.sort());
  assert.deepEqual(asked().map((a) => a.url), ['https://www.youtube.com/watch?v=aqz-KE-bpKQ']);
});

test('pages without sizes are not guessed at', async () => {
  const live = { ...player, videoDetails: { isLive: true } };
  for (const text of ['', '<html>', page({}), page({ streamingData: {} }), page(live), 'ytInitialPlayerResponse = {"a": {', 'ytInitialPlayerResponse = {bad}']) {
    const { context } = extension(() => ({ text }));
    assert.equal(await context.readPageSizes('https://youtu.be/aqz-KE-bpKQ'), null, text.slice(0, 60));
  }
  const { context } = extension(() => ({ ok: false }));
  assert.equal(await context.readPageSizes('https://youtu.be/aqz-KE-bpKQ'), null);
});

test('only YouTube videos are read from their page', async () => {
  const { context, asked } = extension(() => ({ text: page(player) }));
  for (const url of ['https://example.com/watch?v=aqz-KE-bpKQ', 'https://notyoutube.com/watch?v=aqz-KE-bpKQ', 'https://www.youtube.com/', 'https://www.youtube.com/playlist?list=PL123']) {
    assert.equal(await context.readPageSizes(url), null, url);
  }
  assert.equal(asked().length, 0);
});
