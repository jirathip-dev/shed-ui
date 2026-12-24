((ask) => {
  const LIMIT = 24000;
  const TAKES = 'a[href],button,input,select,textarea,summary,[contenteditable=""],[contenteditable="true"],[onclick],' +
    '[role=button],[role=link],[role=checkbox],[role=radio],[role=tab],[role=menuitem],[role=option],[role=switch],[role=combobox],[role=textbox]';
  const short = (text, most = 120) => {
    const flat = (text || '').replace(/\s+/g, ' ').trim();
    return flat.length > most ? flat.slice(0, most) + '…' : flat;
  };
  const look = () => {
    const lines = [];
    const seen = [];
    let words = '';
    const flush = () => { const line = short(words, 2000); if (line) lines.push(line); words = ''; };
    const name = (el) => {
      const by = (el.getAttribute('aria-labelledby') || '').split(/\s+/).map((id) => id && document.getElementById(id)).filter(Boolean);
      return short(el.getAttribute('aria-label') || by.map((b) => b.textContent).join(' ') || (el.labels && el.labels[0] && el.labels[0].textContent) ||
        el.placeholder || (/^(INPUT|SELECT|TEXTAREA)$/.test(el.tagName) ? '' : el.innerText) || el.title || el.alt || el.name || (el.querySelector && el.querySelector('img[alt]') || {}).alt);
    };
    const tell = (el) => {
      const tag = el.tagName;
      const type = (el.type || '').toLowerCase();
      let kind = el.getAttribute('role') || (tag === 'A' ? 'link' : tag === 'SELECT' ? 'select' : tag === 'TEXTAREA' ? 'textbox' : tag === 'INPUT' ? type || 'text' : tag === 'BUTTON' || tag === 'SUMMARY' ? 'button' : el.isContentEditable ? 'textbox' : 'button');
      let more = '';
      if (tag === 'SELECT') more = ` = "${short(el.selectedOptions[0] && el.selectedOptions[0].text)}" of ${[...el.options].slice(0, 30).map((o) => short(o.text, 40)).join(' | ')}`;
      else if (type === 'password') more = el.value ? ' (filled)' : '';
      else if (type === 'checkbox' || type === 'radio') more = el.checked ? ' (on)' : ' (off)';
      else if ((tag === 'INPUT' && !/^(button|submit|reset|image|file)$/.test(type)) || tag === 'TEXTAREA') more = ` = "${short(el.value)}"`;
      if (tag === 'A') more = ` -> ${short(el.getAttribute('href'), 200)}`;
      if (el.disabled || el.getAttribute('aria-disabled') === 'true') more += ' (disabled)';
      const label = name(el) || (tag === 'INPUT' && /^(button|submit|reset)$/.test(type) ? el.value : '');
      seen.push({ el, label: short(label) });
      flush();
      lines.push(`[${seen.length}] ${kind} "${label}"${more}`);
    };
    const walk = (at) => {
      if (at.nodeType === 3) { words += at.data; return; }
      if (at.nodeType === 11) { at.childNodes.forEach(walk); return; }
      if (at.nodeType !== 1 || /^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE|HEAD|SVG)$/i.test(at.tagName)) return;
      const style = getComputedStyle(at);
      if (style.display === 'none' || style.visibility === 'hidden' || at.getAttribute('aria-hidden') === 'true') return;
      if (at.matches(TAKES)) { tell(at); return; }
      if (at.tagName === 'IMG') { if (at.alt) words += ` (picture: ${short(at.alt)}) `; return; }
      if (at.tagName === 'BR') { flush(); return; }
      if (at.tagName === 'IFRAME') {
        flush();
        let inner = null;
        try { inner = at.contentDocument; } catch (e) { inner = null; }
        if (inner && inner.body) walk(inner.body); else lines.push(`(a frame of ${short(at.src, 200)} that cannot be read)`);
        return;
      }
      const block = !/^(inline|contents)/.test(style.display);
      const head = /^H([1-6])$/.exec(at.tagName);
      if (block) flush();
      if (head) words += '#'.repeat(Number(head[1])) + ' ';
      if (at.tagName === 'LI') words += '- ';
      (at.shadowRoot || at).childNodes.forEach(walk);
      if (block) flush(); else if (/^T[DH]$/.test(at.tagName)) words += ' ';
    };
    if (document.body) walk(document.body);
    flush();
    window.__shedSeen = seen;
    const all = document.documentElement;
    const text = lines.join('\n');
    return `Title: ${document.title}\nAddress: ${location.href}\nScrolled to ${Math.round(scrollY)} of ${Math.max(0, all.scrollHeight - innerHeight)}\n\n` +
      (text.length > LIMIT ? text.slice(0, LIMIT) + '\n(The rest is left out)' : text);
  };
  const find = (n) => {
    const { el, label } = (window.__shedSeen || [])[n - 1] || {};
    if (!el || !el.isConnected) throw new Error(`There is no element ${n} on the page now. Look again first`);
    if (label !== short(ask.name)) throw new Error(`Element ${n} is named "${label}" now, not "${short(ask.name)}". Look again first`);
    el.scrollIntoView({ block: 'center', inline: 'center' });
    return el;
  };
  const press = (el) => {
    const box = el.getBoundingClientRect();
    const how = { bubbles: true, cancelable: true, composed: true, view: window, button: 0, clientX: box.left + box.width / 2, clientY: box.top + box.height / 2 };
    for (const [make, kind] of [[PointerEvent, 'pointerdown'], [MouseEvent, 'mousedown'], [PointerEvent, 'pointerup'], [MouseEvent, 'mouseup']]) el.dispatchEvent(new make(kind, how));
    if (el.focus) el.focus();
    el.click();
  };
  const put = (el, value) => {
    const kind = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement : el.tagName === 'SELECT' ? HTMLSelectElement : HTMLInputElement;
    Object.getOwnPropertyDescriptor(kind.prototype, 'value').set.call(el, value);
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
  };
  const enter = (el) => {
    const key = { key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true, cancelable: true };
    const free = el.dispatchEvent(new KeyboardEvent('keydown', key));
    if (free && el.form && el.tagName !== 'TEXTAREA') el.form.requestSubmit();
    el.dispatchEvent(new KeyboardEvent('keyup', key));
  };
  const work = {
    look,
    press: () => { press(find(ask.at)); return ''; },
    type: () => {
      const el = find(ask.at);
      el.focus();
      if (el.isContentEditable) {
        getSelection().selectAllChildren(el);
        document.execCommand('insertText', false, ask.text);
      } else if ('value' in el) put(el, ask.text);
      else throw new Error(`Element ${ask.at} takes no text`);
      if (ask.enter) enter(el);
      return '';
    },
    choose: () => {
      const el = find(ask.at);
      const wanted = [...(el.options || [])].find((o) => o.value === ask.text || o.text.trim() === ask.text);
      if (!wanted) throw new Error(`Element ${ask.at} does not offer that`);
      put(el, wanted.value);
      return '';
    },
    scroll: () => { scrollBy({ top: ask.by * innerHeight * 0.9, behavior: 'instant' }); return ''; },
  };
  try { return work[ask.do](); } catch (e) { return `\u0000${e.message || e}`; }
})
