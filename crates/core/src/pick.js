(() => {
  if (window.__shedPicking) return '';
  window.__shedPicking = true;
  window.__shedPicked = '';
  const box = document.createElement('div');
  box.style.cssText = 'position:fixed;z-index:2147483647;pointer-events:none;border:2px solid #4f6ef7;background:rgba(79,110,247,.15);border-radius:3px';
  document.documentElement.appendChild(box);
  const path = (el) => {
    const parts = [];
    for (let at = el; at && at.nodeType === 1 && parts.length < 5; at = at.parentElement) {
      if (at.id) { parts.unshift('#' + CSS.escape(at.id)); break; }
      const same = at.parentElement ? [...at.parentElement.children].filter((c) => c.tagName === at.tagName) : [];
      const name = at.tagName.toLowerCase();
      parts.unshift(same.length > 1 ? `${name}:nth-of-type(${same.indexOf(at) + 1})` : name);
    }
    return parts.join(' > ');
  };
  const over = (e) => {
    const r = e.target.getBoundingClientRect();
    Object.assign(box.style, { left: r.left + 'px', top: r.top + 'px', width: r.width + 'px', height: r.height + 'px' });
  };
  const end = () => {
    box.remove();
    window.__shedPicking = false;
    document.removeEventListener('pointermove', over, true);
    document.removeEventListener('pointerdown', over, true);
    document.removeEventListener('click', pick, true);
    document.removeEventListener('keydown', key, true);
  };
  const pick = (e) => {
    e.preventDefault();
    e.stopImmediatePropagation();
    const html = e.target.outerHTML.replace(/\s+/g, ' ');
    window.__shedPicked = `On ${location.href}, the element \`${path(e.target)}\`:\n\`\`\`html\n${html.slice(0, 600)}${html.length > 600 ? '…' : ''}\n\`\`\`\n`;
    end();
  };
  const key = (e) => { if (e.key === 'Escape') { e.preventDefault(); end(); } };
  document.addEventListener('pointermove', over, true);
  document.addEventListener('pointerdown', over, true);
  document.addEventListener('click', pick, true);
  document.addEventListener('keydown', key, true);
  return '';
})()
