// Reports the website's theme color for the frosted-glass window chrome.
// Event-driven only: no polling timers or animation frames at rest.
(() => {
  if (window.top !== window) return;
  let lastKey = '';
  let timer = null;
  let probe = null;

  const parseColor = (raw) => {
    if (!raw || typeof raw !== 'string') return null;
    const text = raw.trim();
    if (!text || text === 'transparent' || text === 'inherit' || text === 'initial' || text === 'unset') {
      return null;
    }
    let resolved = text;
    if (!/^rgba?\(/i.test(resolved)) {
      if (!probe) {
        probe = document.createElement('span');
        probe.style.cssText = 'position:fixed;left:-9999px;top:-9999px;width:0;height:0;pointer-events:none;visibility:hidden;';
      }
      const host = document.body || document.documentElement;
      if (!host) return null;
      probe.style.color = '';
      probe.style.color = resolved;
      if (!probe.style.color) return null;
      host.appendChild(probe);
      resolved = getComputedStyle(probe).color;
      host.removeChild(probe);
    }
    const m = resolved.match(/^rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:[,/\s]+([\d.]+))?\s*\)$/i);
    if (!m) return null;
    const a = m[4] === undefined ? 1 : parseFloat(m[4]);
    if (!Number.isFinite(a) || a < 0.25) return null;
    const r = Math.round(Math.min(255, Math.max(0, parseFloat(m[1]))));
    const g = Math.round(Math.min(255, Math.max(0, parseFloat(m[2]))));
    const b = Math.round(Math.min(255, Math.max(0, parseFloat(m[3]))));
    if (!Number.isFinite(r) || !Number.isFinite(g) || !Number.isFinite(b)) return null;
    return [r, g, b];
  };

  const bgOf = (el) => {
    if (!el || el.nodeType !== 1) return null;
    try {
      return parseColor(getComputedStyle(el).backgroundColor);
    } catch {
      return null;
    }
  };

  const pickColor = () => {
    // 1. <meta name="theme-color"> matching active media query
    const metas = document.querySelectorAll('meta[name="theme-color" i]');
    for (const m of metas) {
      const media = m.getAttribute('media');
      if (media && typeof matchMedia === 'function') {
        try {
          if (!matchMedia(media).matches) continue;
        } catch {
          continue;
        }
      }
      const c = parseColor(m.getAttribute('content'));
      if (c) return c;
    }

    // 2. Top-center elements
    if (typeof document.elementsFromPoint === 'function' && innerWidth > 0) {
      const els = document.elementsFromPoint(Math.floor(innerWidth / 2), 6);
      for (let i = 0; i < Math.min(els.length, 6); i++) {
        const c = bgOf(els[i]);
        if (c) return c;
      }
    }

    // 3. header / nav / body / documentElement
    for (const el of [
      document.querySelector('header, nav'),
      document.body,
      document.documentElement,
    ]) {
      const c = bgOf(el);
      if (c) return c;
    }
    return null;
  };

  const report = () => {
    timer = null;
    const c = pickColor();
    if (!c) return;
    const key = `${c[0]},${c[1]},${c[2]}`;
    if (key === lastKey) return;
    lastKey = key;
    window.chrome?.webview?.postMessage({
      channel: 'lumo.theme-color',
      r: c[0],
      g: c[1],
      b: c[2],
    });
  };

  const schedule = () => {
    if (timer !== null) clearTimeout(timer);
    timer = setTimeout(report, 120);
  };

  const attachObservers = () => {
    const mo = new MutationObserver(schedule);
    if (document.head) {
      mo.observe(document.head, {
        childList: true,
        subtree: true,
        attributes: true,
        attributeFilter: ['content', 'media'],
      });
    }
    if (document.documentElement) {
      mo.observe(document.documentElement, {
        attributes: true,
        attributeFilter: ['class', 'style', 'data-theme', 'data-color-mode'],
      });
    }
    if (document.body) {
      mo.observe(document.body, {
        attributes: true,
        attributeFilter: ['class', 'style', 'data-theme', 'data-color-mode'],
      });
    }
    report();
  };

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', attachObservers, { once: true });
  } else {
    attachObservers();
  }
  window.addEventListener('load', schedule, { once: true });
  window.addEventListener('popstate', schedule);
  window.addEventListener('hashchange', schedule);
  if (typeof matchMedia === 'function') {
    const mq = matchMedia('(prefers-color-scheme: dark)');
    if (typeof mq.addEventListener === 'function') {
      mq.addEventListener('change', schedule);
    }
  }
})();
