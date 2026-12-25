(() => {
  if (window.__shedTraced) return '';
  const show = (text, css) => {
    const el = document.createElement('div');
    el.textContent = text;
    el.style.cssText = 'position:fixed;z-index:2147483647;pointer-events:none;' + css;
    document.documentElement.appendChild(el);
    setTimeout(() => el.remove(), 900);
    return el;
  };
  const press = (e) => show('', `left:${e.clientX - 16}px;top:${e.clientY - 16}px;width:32px;height:32px;border-radius:50%;border:3px solid #4f6ef7;background:rgba(79,110,247,.25);box-sizing:border-box`);
  let last = null;
  const key = (e) => {
    if (['Shift', 'Control', 'Alt', 'Meta'].includes(e.key)) return;
    const secret = e.target && e.target.type === 'password';
    const signs = (e.ctrlKey ? '⌃' : '') + (e.altKey ? '⌥' : '') + (e.metaKey ? '⌘' : '');
    if (last) last.remove();
    last = show(secret ? '•' : signs + (e.key === ' ' ? 'Space' : e.key), 'left:50%;bottom:24px;transform:translateX(-50%);padding:6px 14px;border-radius:10px;background:rgba(0,0,0,.75);color:#fff;font:600 18px system-ui');
  };
  document.addEventListener('pointerdown', press, true);
  document.addEventListener('keydown', key, true);
  window.__shedTraced = () => {
    document.removeEventListener('pointerdown', press, true);
    document.removeEventListener('keydown', key, true);
    window.__shedTraced = null;
  };
  return '';
})()
