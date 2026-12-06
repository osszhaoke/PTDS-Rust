import type {Snapshot} from '../src/contract.js';
import {Element} from './fake-element.js';

// Start a fresh Node process for each system locale so module initialization
// follows the same language selection as a WebView without a saved preference.
const locale = navigator.language.split('-')[0];
if (locale !== 'zh' && locale !== 'en') throw new Error('Run under zh-CN or en-US');
const expected = locale === 'zh'
  ? {unknown: '结果未知，请回查原请求', duration: '1 时 0 分'}
  : {unknown: 'Outcome unknown. Look up the original request.', duration: '1 h 0 min'};

const cards = new Element();
const body = new Element();
body.dataset.page = 'analysis';
Object.assign(globalThis, {document: {
  body,
  createElement: () => new Element(),
  querySelector: (selector: string) => selector === '#analysis-cards' ? cards : null,
  querySelectorAll: () => [],
}});

const {Connect} = await import('../src/connect.js');
const sleep = {
  is_current: true, is_effective: true, status: 'ACTIVE', revision: '2',
  row: {metric_id: 'SLEEP.PERIOD_DURATION', canonical_value: '3600', unit: 's',
    value_state: 'EXACT', nature: 'SYNTHETIC', observed_date: '',
    location: {location: {vendor_day: '2026-11-12'}}},
};
const state: Snapshot = {state: {state: 'DELIVERY_UNKNOWN', allowed_actions: ['QUERY'],
  observations: {'SLEEP.PERIOD_DURATION': {rows: [sleep], offset: '0', end: true}}},
  review: null, error: null};
const api = {async invoke<T>() { return state as T; }};
const status = new Element();
const component = new Connect(api, status as unknown as HTMLElement, new Element() as unknown as HTMLElement,
  new Element() as unknown as HTMLElement, new Element() as unknown as HTMLElement);
await component.poll();
if (status.textContent !== expected.unknown) throw new Error('Unexpected delivery status: ' + status.textContent);

function containsSleepRow(element: Element): boolean {
  return element.textContent.startsWith(expected.duration + ' · 2026-11-12 · ')
    || element.children.some(containsSleepRow);
}
if (!containsSleepRow(cards)) throw new Error('Missing localized duration and vendor date');
console.log(locale, status.textContent, expected.duration, '2026-11-12');
