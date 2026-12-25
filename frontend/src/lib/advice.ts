import type { SlowReason } from '../types';

interface Advice {
  label: string;
  section: string | null;
}

export const ADVICE: Record<SlowReason, Advice> = {
  certificate: { label: 'This SSL torrent needs a certificate from its publisher. Add it in the Options tab.', section: null },
  i2p: { label: 'This torrent uses I2P, but I2P is not connected. Start your I2P router and turn on I2P.', section: 'torrent' },
  limit: { label: 'A speed limit is holding this torrent back.', section: 'seeding' },
  uploadLimit: { label: 'The upload limit is very low, so others send you less.', section: 'seeding' },
  peerLimit: { label: 'The peer limit is low, so only a few connections are allowed.', section: 'torrent' },
  trackersOff: { label: 'Trackers are turned off, so fewer people are found.', section: 'trackers' },
  trackers: { label: 'The trackers of this torrent do not answer. Faster ones can help.', section: 'trackers' },
  dhtOff: { label: 'DHT is turned off, so fewer people are found.', section: 'torrent' },
  noSeeds: { label: 'Nobody who has the whole torrent is online right now. It goes on when someone comes back.', section: null },
  few: { label: 'Only a few or slow people share this torrent right now. Your settings are fine.', section: null }
};
