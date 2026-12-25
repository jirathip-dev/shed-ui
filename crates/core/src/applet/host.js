(() => {
  const given = GIVEN;
  const wanted = ["tools/call", "resources/read", "ui/open-link", "ui/message", "ui/update-model-context", "ui/request-display-mode"];
  const waits = new Map();
  let { dark, touch, looks, kept } = given;
  let [asks, next, high, whole, loaded] = [[], 1, 200, false, false];
  const frame = document.createElement("iframe");
  const say = (message) => frame.contentWindow?.postMessage({ jsonrpc: "2.0", ...message }, "*");
  const paint = () => {
    document.documentElement.style.cssText = `color-scheme:${dark ? "dark" : "light"};background:${looks[dark ? 1 : 0]["--color-background-primary"]}`;
    document.body.style.cssText = `margin:0;height:${whole ? "100vh" : `${high}px`}`;
    frame.style.cssText = "display:block;border:0;width:100%;height:100%";
  };
  const context = () => ({
    theme: dark ? "dark" : "light",
    styles: { variables: looks[dark ? 1 : 0] },
    displayMode: whole ? "fullscreen" : "inline",
    availableDisplayModes: ["inline", "fullscreen"],
    containerDimensions: whole ? { width: innerWidth, height: innerHeight } : { width: innerWidth, maxHeight: given.tallest },
    platform: touch ? "mobile" : "desktop",
    locale: navigator.language,
    timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    userAgent: "shed-ui",
    deviceCapabilities: { touch, hover: !touch },
    safeAreaInsets: { top: 0, right: 0, bottom: 0, left: 0 },
    toolInfo: { tool: kept.tool },
  });
  const changed = () => {
    paint();
    say({ method: "ui/notifications/host-context-changed", params: context() });
  };
  const hello = (params) => ({
    protocolVersion: params?.protocolVersion ?? "2026-01-26",
    hostInfo: { name: "shed-ui", version: "1" },
    hostCapabilities: {
      openLinks: {},
      serverTools: {},
      serverResources: {},
      logging: {},
      message: { text: {} },
      updateModelContext: { text: {}, structuredContent: {} },
      sandbox: { csp: kept.csp },
    },
    hostContext: context(),
  });
  const asked = ({ id, method, params }) => {
    if (method === "ui/initialize") return say({ id, result: hello(params) });
    if (method === "ping") return say({ id, result: {} });
    if (!wanted.includes(method)) return say({ id, error: { code: -32601, message: "shed-ui does not know that method" } });
    if (waits.size >= 16) return say({ id, error: { code: -32000, message: "Too many requests are waiting" } });
    waits.set(next, id);
    asks.push({ id: next++, method, mode: method === "ui/request-display-mode" ? String(params?.mode) : null, body: JSON.stringify({ method, params }) });
  };
  const told = (method, params) => {
    if (method === "ui/notifications/initialized") {
      say({ method: "ui/notifications/tool-input", params: { arguments: kept.input ?? {} } });
      say({ method: "ui/notifications/tool-result", params: kept.result });
    }
    if (method === "ui/notifications/size-changed" && Number(params?.height) > 0) {
      high = Math.min(Math.ceil(Number(params.height)), given.tallest);
      paint();
    }
  };
  addEventListener("message", ({ source, data }) => {
    if (source !== frame.contentWindow || typeof data?.method !== "string") return;
    if (data.id === undefined) told(data.method, data.params);
    else asked(data);
  });
  addEventListener("resize", changed);
  frame.addEventListener("load", () => {
    if (!loaded) return void (loaded = true);
    frame.remove();
    waits.clear();
    document.body.textContent = "This view left its own page and was stopped";
    document.body.style.cssText = "margin:12px;font:13px system-ui;color:gray";
  });
  frame.setAttribute("sandbox", "allow-scripts allow-forms");
  frame.title = kept.tool?.title ?? kept.tool?.name ?? "";
  frame.srcdoc = `<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${given.rules}"><meta name="color-scheme" content="light dark">${kept.html}`;
  document.body.append(frame);
  paint();
  window.shedUi = {
    take: () => JSON.stringify({ high, asks: asks.splice(0) }),
    give: (id, answer) => {
      if (!waits.has(id)) return;
      say({ id: waits.get(id), ...answer });
      waits.delete(id);
    },
    look: (now) => {
      dark = now;
      changed();
    },
    fill: (now) => {
      whole = now;
      changed();
    },
  };
})();
