import { failureOf } from './failures';
import { t } from './i18n.svelte';

export function failureText(error: string): string {
  const known = failureOf(error);
  return known ? t(known.desc, { code: known.code }) : error;
}
