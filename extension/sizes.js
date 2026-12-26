const SIZE_HEIGHTS = [6480, 4320, 2880, 2160, 1440, 1080, 720, 480, 360, 240, 144];

function objectAt(text, start) {
  let depth = 0;
  let quoted = false;
  for (let i = start; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '\\') i++;
      else if (c === '"') quoted = false;
    } else if (c === '"') quoted = true;
    else if (c === '{') depth++;
    else if (c === '}' && --depth === 0) return JSON.parse(text.slice(start, i + 1));
  }
  return null;
}

function playerSizes(player) {
  const data = player?.streamingData;
  if (!data || player.videoDetails?.isLive) return null;
  const seconds = Number(player.videoDetails?.lengthSeconds) || 0;
  const formats = [...(data.adaptiveFormats || []), ...(data.formats || [])].map((f) => {
    const codecs = /codecs="([^"]*)"/.exec(f.mimeType || '')?.[1] || '';
    const bytes = Number(f.contentLength) || 0;
    const rate = Number(f.averageBitrate || f.bitrate) || 0;
    return {
      height: Number(f.height) || 0,
      codecs,
      both: codecs.includes(','),
      size: bytes || Math.round(((Number(f.approxDurationMs) / 1000 || seconds) * rate) / 8),
      exact: bytes > 0,
      rate,
      fps: Number(f.fps) || 0,
      channels: Number(f.audioChannels) || 0,
      plain: !/HDR/.test(f.qualityLabel || ''),
      own: f.audioTrack ? f.audioTrack.audioIsDefault === true : true,
      even: f.isDrc !== true
    };
  }).filter((f) => f.size > 0 && f.channels <= 2);
  const best = (list, rank) => list.reduce((a, b) => {
    if (!a) return b;
    const [x, y] = [rank(a), rank(b)];
    const at = x.findIndex((v, i) => v !== y[i]);
    return at >= 0 && y[at] > x[at] ? b : a;
  }, null);
  const everywhere = (f) => /^avc/.test(f.codecs);
  const videos = formats.filter((f) => f.height > 0);
  const sound = (codec) => best(formats.filter((f) => !f.height), (f) => [+f.codecs.startsWith(codec), +f.own, +f.even, f.rate]);
  const codecRank = (f) => (/^avc1/.test(f.codecs) ? 3 : /^vp0?9/.test(f.codecs) ? 2 : /^av01/.test(f.codecs) ? 1 : 0);
  const aac = sound('mp4a');
  const opus = sound('opus');
  const sizes = {};
  const tell = (id, cap, from = videos) => {
    const within = from.filter((f) => f.height <= cap);
    const pool = within.length ? within : from;
    if (!pool.length) return;
    const top = within.length ? Math.max(...pool.map((f) => f.height)) : Math.min(...pool.map((f) => f.height));
    const video = best(pool.filter((f) => f.height === top), (f) => [+f.plain, codecRank(f), f.fps, f.rate]);
    if (!video.both && !aac) return;
    sizes[id] = video.both ? { size: video.size, exact: video.exact } : { size: video.size + aac.size, exact: video.exact && aac.exact };
  };
  tell('best', Infinity);
  tell('best-h264', Infinity, videos.filter(everywhere));
  for (const h of SIZE_HEIGHTS) tell(String(h), h);
  if (aac) {
    sizes['audio-m4a'] = { size: aac.size, exact: aac.exact };
    sizes['audio-aac'] = { size: aac.size, exact: false };
  }
  if (opus) sizes['audio-opus'] = { size: opus.size, exact: false };
  if (seconds) for (const [id, rate] of [['mp3', 30625], ['vorbis', 48000], ['wav', 192000], ['flac', 200000], ['alac', 200000]]) sizes[`audio-${id}`] = { size: seconds * rate, exact: false };
  return videos.length || aac ? { sizes, heights: [...new Set(videos.map((f) => f.height))].sort((a, b) => b - a), h264Height: Math.max(0, ...videos.filter(everywhere).map((f) => f.height)), audioOnly: false } : null;
}
