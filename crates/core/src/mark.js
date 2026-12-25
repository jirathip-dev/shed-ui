(() => {
  if (window.__shedPicking) return '';
  window.__shedPicking = true;
  window.__shedPicked = '';
  const sheet = document.createElement('div');
  sheet.style.cssText = 'position:fixed;inset:0;z-index:2147483646;cursor:crosshair;touch-action:none;background:rgba(0,0,0,.18)';
  const box = document.createElement('div');
  box.style.cssText = 'position:fixed;z-index:2147483647;pointer-events:none;border:2px solid #4f6ef7;background:rgba(79,110,247,.15);border-radius:3px;display:none';
  document.documentElement.append(sheet, box);
  let from = null;
  const area = (e) => {
    const [x, y] = [Math.min(from.x, e.clientX), Math.min(from.y, e.clientY)];
    return { x, y, w: Math.abs(from.x - e.clientX), h: Math.abs(from.y - e.clientY) };
  };
  const end = () => {
    sheet.remove();
    box.remove();
    window.__shedPicking = false;
    document.removeEventListener('keydown', key, true);
  };
  const inside = (r) => {
    const found = new Set();
    for (let i = 1; i < 6; i++) for (let j = 1; j < 6; j++) {
      const el = document.elementFromPoint(r.x + (r.w * i) / 6, r.y + (r.h * j) / 6);
      const words = el && (el.innerText || el.alt || el.getAttribute('aria-label') || '').replace(/\s+/g, ' ').trim();
      if (words && words.length < 200) found.add(`${el.tagName.toLowerCase()} “${words.slice(0, 80)}”`);
    }
    return [...found].slice(0, 8);
  };
  sheet.addEventListener('pointerdown', (e) => {
    from = { x: e.clientX, y: e.clientY };
    sheet.setPointerCapture(e.pointerId);
  });
  sheet.addEventListener('pointermove', (e) => {
    if (!from) return;
    const r = area(e);
    Object.assign(box.style, { display: 'block', left: r.x + 'px', top: r.y + 'px', width: r.w + 'px', height: r.h + 'px' });
  });
  sheet.addEventListener('pointerup', (e) => {
    if (!from) return;
    const r = area(e);
    from = null;
    if (r.w < 6 || r.h < 6) return;
    end();
    const size = [r.x, r.y, r.w, r.h].map(Math.round);
    const held = inside(r);
    const text = `On ${location.href}, the part in the picture, ${size[2]} by ${size[3]} at ${size[0]}, ${size[1]}${held.length ? `. It holds ${held.join(', ')}` : ''}: `;
    requestAnimationFrame(() => requestAnimationFrame(() => { window.__shedPicked = JSON.stringify({ rect: size, text }); }));
  });
  const key = (e) => { if (e.key === 'Escape') { e.preventDefault(); end(); } };
  document.addEventListener('keydown', key, true);
  return '';
})()
