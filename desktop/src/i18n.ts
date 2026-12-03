import type catalog from './messages.json';
type Catalog=typeof catalog;
// The native WebView receives the same public catalog at document start. Standalone
// WebKit and frontend tests can load it as a normal JSON module.
const embedded=(globalThis as typeof globalThis & {__PTDS_MESSAGES__?:Catalog}).__PTDS_MESSAGES__;
const messages:Catalog=embedded ?? (await import('./messages.json',{with:{type:'json'}})).default;

export type MessageKey = keyof typeof messages;
export type Language = 'zh' | 'en';

const preference = typeof document === 'undefined' ? undefined : document.documentElement?.dataset?.uiLanguage;
const systemEnglish = typeof navigator !== 'undefined' && /^en(?:-|$)/i.test(navigator.language);
export let language: Language = preference === 'en' || (preference !== 'zh' && systemEnglish) ? 'en' : 'zh';
export let english = language === 'en';

export function changeLanguage(next:Language):void {
  language=next;
  english=next==='en';
  document.documentElement.dataset.uiLanguage=next;
  document.documentElement.lang=english?'en':'zh-CN';
}
export const text = (zh: string, en: string): string => english ? en : zh;

interface Fields {
  'whoop.start.detail': {zone:string};
  'review.reply.absent': {request:string};
  'review.reply.pending': {request:string};
  'review.reply.unresolved': {request:string};
  'review.reply.found': {request:string; state:string};
  'review.reply.lookup': {request:string};
  'review.reply.unknown': {request:string};
  'review.reply.unknown_save': {request:string};
  'review.withdraw.connection': {connection:string};
  'review.withdraw.receipt': {request:string};
  'sync.page': {page: number};
  'file.confirm.one': {count: number};
  'file.confirm.many': {count: number};
  'asset.page.one': Fields['asset.page.count'];
  'analysis.active.one': Fields['analysis.active.count'];
  "oauth.diagnostic": { profile: unknown; stage: unknown; issuer: unknown; callbackScope: unknown; exchange: unknown; tokenScope: unknown };
  "installation.provider.scope": { provider: unknown; scope: unknown; callback: unknown };
  "installation.endpoints": { profile: unknown; issuer: unknown; authorization: unknown; token: unknown };
  "installation.provider.unconfigured": { provider: unknown };
  "asset.version.provenance": { status: unknown; revision: unknown; currentRevision: unknown; sourceType: unknown; sourceId: unknown; nature: unknown; trustTier: unknown; trustBasis: unknown; recorded: unknown; observed: unknown };
  "installation.app": { app: unknown };
  "installation.service": { origin: unknown };
  "installation.account.scope": { scope: unknown };
  "analysis.active.count": { count: unknown; offset: unknown; revision: unknown };
  "receipt.local.location": { target: unknown; effect: unknown };
  "asset.page.count": { total: unknown; visible: unknown; offset: unknown };
  "installation.new.access": { permission: unknown };
  "oauth.connection.summary": { status: unknown };
  "supplement.scope": { revision: unknown; origin: unknown };
  "health.save.counts": { read: unknown; added: unknown; revised: unknown; unchanged: unknown; pages: unknown };
  "receipt.window": { start: unknown; end: unknown; outcome: unknown };
  "asset.value.unknown": { state: unknown };
}
export function msg<K extends MessageKey>(key:K, ...args: K extends keyof Fields ? [Fields[K]] : []):string {
  const values=(args[0]??{}) as Record<string,unknown>;
  return messages[key][language].replace(/\{([A-Za-z][A-Za-z0-9]*)\}/g,(_,field:string)=>String(values[field]??''));
}
