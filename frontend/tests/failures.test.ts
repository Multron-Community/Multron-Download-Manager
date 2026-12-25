import { test } from 'node:test';
import assert from 'node:assert/strict';
import { failureOf } from '../src/lib/failures.ts';

const starts = (error: string, words: string) => {
  const found = failureOf(error);
  assert.ok(found, `no explanation for: ${error}`);
  assert.ok(found.desc.startsWith(words), `${error} is explained as: ${found.desc}`);
  return found;
};

test('the errors people really see are explained in plain words', () => {
  assert.equal(starts('server answered HTTP 404 Not Found', 'The file is no longer').code, 404);
  assert.equal(starts('server answered HTTP 410 Gone', 'The file is no longer').code, 410);
  assert.equal(starts('server answered HTTP 401 Unauthorized', 'This site wants a login').code, 401);
  assert.equal(starts('server answered HTTP 403 Forbidden', 'The server refused').code, 403);
  assert.equal(starts('ERROR: unable to download video data: HTTP Error 403: Forbidden', 'The server refused').code, 403);
  assert.equal(starts('server answered HTTP 503 Service Unavailable; the site asks to wait 30 s', 'The server is busy').code, 503);
  assert.equal(starts('server answered HTTP 429 Too Many Requests', 'The server is busy').code, 429);
  starts('the server answered HTTP 404 Not Found to one more connection; the link may work only once, so open it again on the site and download it from there', 'The server refused');
  starts('not enough disk space: 50 MB needed, 25 MB free on this drive', 'The drive is full');
  starts('the drive is full; free some space and resume the download', 'The drive is full');
  starts('error writing to file 0 ("f.bin"): /small/f.bin: No space left on device (os error 28)', 'The drive is full');
  starts('could not open /ro/ro.bin.part: Read-only file system (os error 30)', 'The file could not be saved');
  starts('could not open C:\\Windows\\a.bin.part: Access is denied. (os error 5)', 'The file could not be saved');
  starts('error sending request for url (https://expired.example/a): client error (Connect): invalid peer certificate: Expired', 'The certificate of this website');
  starts('error sending request for url (https://a.example/a): client error (Connect): dns error: No such host is known. (os error 11001)', 'The server could not be reached');
  starts('error sending request for url (https://a.example/a): operation timed out', 'The server could not be reached');
  starts('the server stopped sending; reconnecting', 'The server could not be reached');
  starts('download stalled', 'The server could not be reached');
  starts('the file changed on the server; restart the download', 'The file changed');
  starts('the link opens a web page instead of a file (it may have expired or need a login). Try adding it from the browser extension', 'The link opens a web page');
});

test('messages that already say what is wrong stay as they are', () => {
  for (const error of [
    'the site asks you to solve a CAPTCHA (hcaptcha) before it gives the file. Open the link in your browser',
    'SHA-256 does not match',
    'This SSL torrent needs a certificate from its publisher. Add it in the Options tab.',
    'wrong MEGA key',
    'Video unavailable. This video is private',
    'HTTP 200 OK',
    ''
  ])
    assert.equal(failureOf(error), null, error);
});
