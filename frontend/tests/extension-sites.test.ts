import assert from 'node:assert/strict';
import fs from 'node:fs';
import { describe, test } from 'node:test';
import vm from 'node:vm';

const context: any = vm.createContext({ URL });
vm.runInContext(fs.readFileSync(new URL('../../extension/sites.js', import.meta.url), 'utf8'), context);
const sites = context.MultronSites;

const MEDIA: Record<string, [string[], string[]]> = {
  YouTube: [['www.youtube.com/watch?v=aqz-KE-bpKQ', 'm.youtube.com/watch?v=a', 'music.youtube.com/watch?v=a', 'youtube.com/shorts/abc', 'youtube.com/live/abc', 'youtu.be/abc'], ['www.youtube.com/', 'youtube.com/feed/subscriptions', 'youtube.com/@someone', 'youtube.com/results?search_query=a', 'youtu.be/', 'youtube.com/watchlater', 'notyoutube.com/watch?v=a', 'youtube.com.evil.example/watch?v=a']],
  Reddit: [['www.reddit.com/r/videos/comments/1/a/', 'old.reddit.com/r/a/comments/1'], ['www.reddit.com/', 'reddit.com/r/videos/']],
  Instagram: [['www.instagram.com/p/abc/', 'instagram.com/reel/abc/', 'instagram.com/reels/abc/', 'instagram.com/someone/reel/abc/', 'instagram.com/stories/someone/123/', 'instagram.com/stories/highlights/123/', 'instagram.com/tv/abc'], ['www.instagram.com/', 'instagram.com/someone/', 'instagram.com/explore/', 'instagram.com/direct/inbox/']],
  X: [['x.com/a/status/1', 'twitter.com/a/status/1', 'mobile.twitter.com/a/status/1'], ['x.com/', 'x.com/home', 'x.com/a', 'netflix.com/a/status/1']],
  TikTok: [['www.tiktok.com/@a/video/1', 'tiktok.com/t/abc'], ['www.tiktok.com/', 'tiktok.com/@a']],
  Vimeo: [['vimeo.com/1234', 'vimeo.com/1234/abcd'], ['vimeo.com/', 'vimeo.com/features']],
  Facebook: [['www.facebook.com/watch/?v=1', 'facebook.com/a/videos/1', 'facebook.com/reel/1', 'fb.watch/abc'], ['www.facebook.com/', 'facebook.com/groups/1', 'fb.watch/']],
  Twitch: [['www.twitch.tv/videos/1', 'twitch.tv/a/clip/b', 'clips.twitch.tv/b'], ['www.twitch.tv/', 'twitch.tv/directory', 'clips.twitch.tv/']],
  Dailymotion: [['www.dailymotion.com/video/x1'], ['www.dailymotion.com/', 'dailymotion.com/a']],
  Bilibili: [['www.bilibili.com/video/BV1'], ['www.bilibili.com/']],
  SoundCloud: [['soundcloud.com/a/b', 'soundcloud.com/a/sets/b'], ['soundcloud.com/', 'soundcloud.com/discover']],
  'the smaller ones': [['streamable.com/a', 'kick.com/a', 'www.threads.net/@a/post/1', 'someone.bandcamp.com/track/a'], ['streamable.com/', 'kick.com/', 'example.org/watch?v=1', 'example.org/video/1']]
};
const FILES: Record<string, [string[], string[]]> = {
  'Google Drive': [['drive.google.com/file/d/1/view', 'drive.google.com/uc?id=1', 'docs.google.com/document/d/1/edit', 'docs.google.com/spreadsheets/d/1', 'docs.google.com/presentation/d/1'], ['drive.google.com/drive/my-drive', 'docs.google.com/', 'google.com/file/d/1', 'mail.google.com/?id=1']],
  Mega: [['mega.nz/file/a#b', 'mega.nz/#!a!b', 'mega.io/file/a'], ['mega.nz/', 'mega.nz/folder/a', 'omega.nz/file/a']],
  MediaFire: [['www.mediafire.com/file/a/b.zip/file'], ['www.mediafire.com/', 'mediafire.com/folder/a']],
  Dropbox: [['www.dropbox.com/s/a/b.zip', 'dropbox.com/scl/fi/a/b.zip'], ['www.dropbox.com/', 'dropbox.com/home']],
  Pixeldrain: [['pixeldrain.com/u/abc'], ['pixeldrain.com/', 'pixeldrain.com/l/abc']]
};

for (const [title, table, page, site] of [['video pages', MEDIA, 'mediaPage', 'mediaSite'], ['file pages', FILES, 'filePage', 'fileSite']] as const) {
  describe(title, () => {
    for (const [name, [yes, no]] of Object.entries(table)) {
      test(`${name}: its ${title} are known`, () => {
        for (const address of yes) {
          assert.equal(sites[page](`https://${address}`), true, address);
          assert.equal(sites[site](`https://${address}`), true, address);
        }
      });
      test(`${name}: other pages are left alone`, () => {
        for (const address of no) assert.equal(sites[page](`https://${address}`), false, address);
      });
    }
  });
}

describe('odd addresses', () => {
  for (const address of [undefined, null, '', 'about:blank', 'chrome://settings/', 'file:///C:/watch?v=1', 'javascript:youtube.com/watch', 'https://', 'ftp://youtube.com/watch', 'data:text/html,youtube.com/watch']) {
    test(`${address} is no page of any site`, () => {
      for (const ask of ['mediaPage', 'filePage', 'mediaSite', 'fileSite']) assert.equal(sites[ask](address), false, ask);
      assert.equal(sites.skippedSite('youtube.com', address), false);
    });
  }
});

describe('the list of skipped sites and types', () => {
  const at = 'https://dl.example.org/a.zip';
  for (const list of ['example.org', 'EXAMPLE.org', 'www.example.org', '*.example.org', '.example.org', 'https://example.org/', 'http://www.example.org:8080/a?b#c', 'a.com, example.org', 'a.com;example.org', 'a.com\nexample.org\n', '  example.org  ', 'dl.example.org', 'm.example.org']) {
    test(`${JSON.stringify(list)} covers dl.example.org`, () => assert.equal(sites.skippedSite(list, at), true));
  }
  for (const list of ['', ' ', ',;', 'ample.org', 'org.example', 'x.dl.example.org', '*', 'https://', undefined, null, 7]) {
    test(`${JSON.stringify(list)} does not cover it`, () => assert.equal(sites.skippedSite(list, at), false));
  }
  for (const list of ['zip', '.zip', '*.zip', 'ZIP', 'pdf zip', 'pdf,zip', 'pdf;zip', '*.PDF; *.ZIP']) {
    test(`${JSON.stringify(list)} covers a .zip`, () => assert.equal(sites.skippedType(list, 'zip'), true));
  }
  for (const list of ['', 'zipx', '7z', 'z', '*', undefined]) {
    test(`${JSON.stringify(list)} leaves a .zip`, () => assert.equal(sites.skippedType(list, 'zip'), false));
  }
  test('a file without a type is never skipped', () => assert.equal(sites.skippedType('zip *. .', ''), false));
});
