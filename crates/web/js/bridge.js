// Routes the existing pages' requests to the worker instead of the network.
// `start.js` and `app.js` are untouched: they still call fetch.
//
// A worker drops messages that arrive before its module finished loading, so
// calls wait for its `ready` message before being posted.
const REQUEST_PATHS = [/^\/api\//, /^\/pdf\//, /^\/epub\//, /^\/download\//];

export function install(worker) {
  const pending = new Map();
  const queue = [];
  let ready = false;
  let nextId = 1;

  const post = (message, transfer) => {
    if (ready) {
      worker.postMessage(message, transfer);
    } else {
      queue.push([message, transfer]);
    }
  };

  worker.onmessage = (event) => {
    const message = event.data;
    if (message.ready) {
      ready = true;
      for (const [queued, transfer] of queue) {
        worker.postMessage(queued, transfer);
      }
      queue.length = 0;
      return;
    }
    if (message.progress) {
      window.dispatchEvent(new CustomEvent("s2e-progress", { detail: message.progress }));
      return;
    }
    const entry = pending.get(message.id);
    if (!entry) {
      return;
    }
    pending.delete(message.id);
    entry(message);
  };

  const call = (message, transfer = []) =>
    new Promise((resolve) => {
      const id = nextId++;
      pending.set(id, resolve);
      post({ id, ...message }, transfer);
    });

  const realFetch = window.fetch.bind(window);

  window.fetch = async (input, init = {}) => {
    const request = input instanceof Request ? input : new Request(input, init);
    const url = new URL(request.url, window.location.href);
    if (url.origin !== window.location.origin) {
      return realFetch(input, init);
    }
    const path = url.pathname + url.search;

    if (path.startsWith("/api/open") && !path.startsWith("/api/open-path")) {
      const bytes = new Uint8Array(await request.arrayBuffer());
      const name = url.searchParams.get("name") || "book.pdf";
      const pages = url.searchParams.get("pages");
      const reply = await call({ kind: "open", name, bytes, pages }, [bytes.buffer]);
      if (!reply.ok) {
        return new Response(reply.error, { status: 400 });
      }
      return new Response(JSON.stringify({ url: "/edit" }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      });
    }

    if (REQUEST_PATHS.some((pattern) => pattern.test(url.pathname))) {
      const body = new Uint8Array(await request.arrayBuffer());
      const reply = await call(
        { kind: "handle", method: request.method, path, body },
        [body.buffer],
      );
      if (!reply.ok) {
        return new Response(reply.error, { status: 500 });
      }
      const headers = { "Content-Type": reply.contentType };
      if (reply.filename) {
        headers["Content-Disposition"] = `attachment; filename="${reply.filename}"`;
      }
      return new Response(reply.body, { status: reply.status, headers });
    }

    return realFetch(input, init);
  };

  return { call };
}
