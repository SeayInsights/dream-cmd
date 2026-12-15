// A small Chrome DevTools Protocol client for the WebView2 window, with no dependency. It is the ~25 lines the four
// hand-written drivers each carried, made testable: the socket is a `Transport`, so the tests speak to it directly.

export interface Transport {
  send(data: string): void;
  onMessage(handler: (data: string) => void): void;
  onClose(handler: () => void): void;
  close(): void;
}

export interface CallOptions {
  timeoutMs?: number;
}

export interface Cdp {
  send<T = unknown>(method: string, params?: Record<string, unknown>, options?: CallOptions): Promise<T>;
  /** Runs a page expression and returns its value; a promise is awaited. Throws what the page threw. */
  evaluate<T = unknown>(expression: string, options?: CallOptions): Promise<T>;
  /** Calls `handler` with the params of each browser event of this method. Returns a function that stops it. */
  on(method: string, handler: (params: unknown) => void): () => void;
  /** How many messages arrived that were not JSON. They are dropped, and counted so a run can say so. */
  malformedMessages(): number;
  close(): void;
}

interface Pending {
  method: string;
  resolve: (value: unknown) => void;
  reject: (error: Error) => void;
  timer: ReturnType<typeof setTimeout>;
}

const DEFAULT_TIMEOUT_MS = 30_000;

export function createCdp(transport: Transport, defaults: CallOptions = {}): Cdp {
  let nextId = 1;
  let closed = false;
  let malformed = 0;
  const pending = new Map<number, Pending>();
  const handlers = new Map<string, Set<(params: unknown) => void>>();

  const failAll = (reason: string) => {
    closed = true;
    for (const [id, call] of pending) {
      clearTimeout(call.timer);
      call.reject(new Error(reason));
      pending.delete(id);
    }
  };

  transport.onMessage((data) => {
    let message: { id?: number; result?: unknown; error?: { message?: string }; method?: string; params?: unknown };
    try {
      message = JSON.parse(data);
    } catch {
      malformed += 1;
      return;
    }
    if (typeof message.id === "number") {
      const call = pending.get(message.id);
      if (!call) return;
      pending.delete(message.id);
      clearTimeout(call.timer);
      if (message.error) call.reject(new Error(`${call.method}: ${message.error.message ?? JSON.stringify(message.error)}`));
      else call.resolve(message.result);
    } else if (typeof message.method === "string") {
      for (const handler of handlers.get(message.method) ?? []) handler(message.params);
    }
  });
  transport.onClose(() => failAll("the connection closed"));

  const send = <T,>(method: string, params: Record<string, unknown> = {}, options: CallOptions = {}): Promise<T> => {
    if (closed) return Promise.reject(new Error("the connection closed"));
    const timeoutMs = options.timeoutMs ?? defaults.timeoutMs ?? DEFAULT_TIMEOUT_MS;
    const id = nextId++;
    return new Promise<T>((resolve, reject) => {
      const timer = setTimeout(() => {
        pending.delete(id);
        reject(new Error(`${method}: no answer within ${timeoutMs} ms`));
      }, timeoutMs);
      pending.set(id, { method, resolve: resolve as (value: unknown) => void, reject, timer });
      transport.send(JSON.stringify({ id, method, params }));
    });
  };

  return {
    send,
    async evaluate<T>(expression: string, options?: CallOptions): Promise<T> {
      const answer = await send<{ result?: { value?: T }; exceptionDetails?: { text?: string; exception?: { description?: string } } }>(
        "Runtime.evaluate",
        { expression, awaitPromise: true, returnByValue: true },
        options
      );
      if (answer.exceptionDetails) {
        const details = answer.exceptionDetails;
        throw new Error(`the page script threw: ${details.exception?.description ?? details.text ?? JSON.stringify(details)}`.slice(0, 400));
      }
      return answer.result?.value as T;
    },
    on(method, handler) {
      const set = handlers.get(method) ?? new Set();
      set.add(handler);
      handlers.set(method, set);
      return () => set.delete(handler);
    },
    malformedMessages: () => malformed,
    close() {
      transport.close();
    }
  };
}

export interface PageInfo {
  type: string;
  url: string;
  webSocketDebuggerUrl: string;
  title?: string;
}

/** The page to drive: a real page (not DevTools, not a worker), optionally one whose address contains some text. */
export function pickPage(pages: PageInfo[], options: { urlIncludes?: string } = {}): PageInfo | undefined {
  return pages.find(
    (page) =>
      page.type === "page" && !page.url.startsWith("devtools") && (options.urlIncludes === undefined || page.url.includes(options.urlIncludes))
  );
}

/** A transport over the platform's WebSocket (Node's own). Resolves when the socket is open. */
export function webSocketTransport(url: string): Promise<Transport> {
  return new Promise((resolve, reject) => {
    const socket = new WebSocket(url);
    let onMessage: (data: string) => void = () => {};
    let onClose: () => void = () => {};
    socket.onmessage = (event) => onMessage(String(event.data));
    socket.onclose = () => onClose();
    socket.onerror = () => reject(new Error(`could not open ${url}`));
    socket.onopen = () =>
      resolve({
        send: (data) => socket.send(data),
        onMessage: (handler) => {
          onMessage = handler;
        },
        onClose: (handler) => {
          onClose = handler;
        },
        close: () => socket.close()
      });
  });
}

/** Connects to a page of the app that has WebView2's remote debugging port open. Throws if no page is there yet. */
export async function connectToPage(port: number, options: { urlIncludes?: string } = {}): Promise<Cdp> {
  const response = await fetch(`http://127.0.0.1:${port}/json`);
  const page = pickPage((await response.json()) as PageInfo[], options);
  if (!page) throw new Error("no page yet");
  return createCdp(await webSocketTransport(page.webSocketDebuggerUrl));
}
