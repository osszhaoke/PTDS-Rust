import {api, showError, t} from './catalog_common.js';

type Skin = 'light' | 'dark';
type Appearance = 'auto' | Skin;

export function palette(mode:Appearance, now:Date):Skin {
  if (mode !== 'auto') return mode;
  const hour = now.getHours();
  return hour >= 7 && hour < 19 ? 'light' : 'dark';
}

export async function installTheme(group:HTMLElement) {
  const toggle = group.querySelector<HTMLButtonElement>('#theme-toggle')!;
  const help = group.querySelector<HTMLElement>('#theme-help')!;
  let saved = await api.invoke<Appearance|null>('ui_theme', {theme:null}) ?? 'auto';
  let desired = saved;
  let writing = false;

  function render() {
    const effective = palette(desired, new Date());
    if (document.documentElement.dataset.theme !== effective) {
      document.documentElement.dataset.theme = effective;
      document.querySelectorAll('.analysis-plot canvas').forEach(el => el.dispatchEvent(new Event('ptds-theme')));
    }
    group.setAttribute('aria-label', t('外观','Appearance'));
    const dark = effective === 'dark';
    group.dataset.effective=effective;
    const target = dark ? t('切换为日间','Switch to light') : t('切换为夜间','Switch to dark');
    const mode = desired==='auto' ? t('按本机时间自动','Automatic by local time') : dark ? t('夜间','Dark') : t('日间','Light');
    const text = mode+' · '+t('按 Home 或按住 Shift 点击恢复自动','Press Home or Shift-click to restore automatic');
    toggle.setAttribute('aria-label', target);
    toggle.title=target+' · '+text;
    if (help.textContent !== text) help.textContent = text;
  }

  async function choose(next:Appearance) {
    desired = next;
    render();
    if (writing) return;
    writing = true;
    try {
      while (desired !== saved) {
        const next = desired;
        try {
          await api.invoke('ui_theme', {theme:next});
          saved = next;
        } catch (err) {
          if (desired === next) desired = saved;
          render();
          showError(err);
        }
      }
    } finally {
      writing = false;
    }
  }

  toggle.onclick = event => void choose(event.shiftKey ? 'auto' : palette(desired,new Date())==='light'?'dark':'light');
  toggle.onkeydown = event => {
    if (event.key==='Home') { event.preventDefault(); void choose('auto'); }
  };
  let timer = 0;
  function tick() {
    window.clearTimeout(timer);
    render();
    timer = window.setTimeout(tick, 60000 - Date.now() % 60000);
  }
  tick();
  window.addEventListener('focus', tick);
  document.addEventListener('visibilitychange', tick);
  return render;
}
