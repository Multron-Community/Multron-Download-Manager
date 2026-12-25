import { api } from './api';

const KEEP = 160;
const known = new Map<string, Promise<string>>();

export function picture(url: string): Promise<string> {
  if (/^(data:image\/|blob:|\/)/i.test(url)) return Promise.resolve(url);
  const have = known.get(url);
  if (have) {
    known.delete(url);
    known.set(url, have);
    return have;
  }
  const loading = api.webPicture(url).then((data) => URL.createObjectURL(new Blob([data as BlobPart])));
  known.set(url, loading);
  loading.catch(() => known.delete(url));
  for (const [old, wait] of known) {
    if (known.size <= KEEP) break;
    known.delete(old);
    wait.then((u) => URL.revokeObjectURL(u)).catch(() => {});
  }
  return loading;
}
