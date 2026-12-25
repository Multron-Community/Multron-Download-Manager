import { t, tc } from './i18n.svelte';
import { STATE_LABEL, type TorrentState } from './torrents';

export const stateText = (state: TorrentState) =>
  state === 'stopped' || state === 'finished' || state === 'queued' ? tc('status', STATE_LABEL[state]) : t(STATE_LABEL[state]);
