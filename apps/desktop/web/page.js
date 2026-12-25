// The button: fetch the demo, start it, and give it the window
// (docs/design/web.md). Nothing big is asked for before it's pressed.
const $ = (id) => document.getElementById(id);
const sizes = JSON.parse(document.querySelector("script[data-sizes]").dataset.sizes);
const total = Object.values(sizes).reduce((a, b) => a + b, 0);
let got = 0;

// A file, counted as it comes, by its size once unpacked.
async function get(name, type) {
  const r = await fetch(new URL(name, import.meta.url));
  if (!r.ok) throw new Error(`${name} didn't come (${r.status}).`);
  const count = new TransformStream({
    transform(part, to) {
      got += part.byteLength;
      $("bar").value = got / total;
      if (got >= total) $("said").textContent = "Starting…";
      to.enqueue(part);
    },
  });
  return new Response(r.body.pipeThrough(count), { headers: { "content-type": type } });
}

async function start() {
  if (!window.WebAssembly || !document.createElement("canvas").getContext("webgl2")) {
    throw new Error("It needs a browser with WebAssembly and WebGL 2.");
  }
  const files = get("sigcord.files", "application/octet-stream").then((r) => r.arrayBuffer());
  // Whichever fails first is said; the other mustn't go unheard.
  files.catch(() => {});
  const app = await import("./sigcord.js");
  await app.default({ module_or_path: get("sigcord_bg.wasm", "application/wasm") });
  await app.start(new Uint8Array(await files));
  $("page").remove();
  document.title = "sigcord demo";
  document.body.classList.add("running");
  performance.mark("sigcord-started");
}

$("try").addEventListener("click", async () => {
  performance.mark("sigcord-pressed");
  $("try").hidden = $("size").hidden = true;
  $("wait").hidden = false;
  try {
    // A crash inside the app only reaches the window, and its promise
    // never settles.
    const crash = new Promise((_, no) => {
      window.addEventListener("error", (e) => no(new Error("It crashed while starting.", { cause: e.error })), { once: true });
      window.addEventListener("unhandledrejection", (e) => no(e.reason), { once: true });
    });
    await Promise.race([start(), crash]);
  } catch (e) {
    console.error(e);
    $("bar").remove();
    $("said").textContent = `The demo didn't start. ${e?.message ?? e} Reload the page to try again.`;
  }
});
