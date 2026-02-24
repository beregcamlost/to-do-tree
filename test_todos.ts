// TODO: migrate to strict TypeScript config
// FIXME: tsconfig paths not resolving in production build

interface User {
  id: string;
  name: string;
  // TODO: add email validation type
  email: string;
  // HACK: using any because API response shape is inconsistent
  metadata: any;
}

// BUG: event listeners are never cleaned up, causing memory leaks
class WebSocketManager {
  private socket: WebSocket | null = null;
  // WARN: no reconnection logic implemented
  private retryCount = 0;

  // TODO: add heartbeat/ping mechanism
  connect(url: string): void {
    // SAFETY: no URL validation before connecting
    this.socket = new WebSocket(url);

    // FIXME: error handler swallows all errors silently
    this.socket.onerror = () => {};

    // HACK: setTimeout to work around race condition
    setTimeout(() => {
      // XXX: remove this artificial delay
      console.log("connected");
    }, 100);
  }

  // PERF: sending messages synchronously blocks the UI thread
  send(data: unknown): void {
    // BUG: doesn't check if socket is in OPEN state
    this.socket?.send(JSON.stringify(data));
    // NOTE: messages over 1MB will be silently dropped by server
  }

  disconnect(): void {
    // FIXME: pending messages are lost on disconnect
    // REVIEW: should we flush the queue before closing?
    this.socket?.close();
    this.socket = null;
  }
}

// TODO: replace with proper state management (Redux/Zustand)
const globalState: Record<string, unknown> = {};

// REVIEW: this function does too many things, needs decomposition
async function fetchUserData(userId: string): Promise<User | null> {
  // TODO: add request caching with stale-while-revalidate
  // HACK: bypassing CORS with proxy, need proper backend setup
  const response = await fetch(`/api/users/${userId}`);

  // BUG: 404 responses are treated as success
  if (!response.ok) {
    // WARN: error details are logged to console in production
    console.error("Failed to fetch user", response.status);
    return null;
  }

  // PERF: parsing entire response body even when only ID is needed
  const data = await response.json();
  // SAFETY: no runtime validation of API response shape
  return data as User;
}

// NOTE: rate limiting is handled server-side only
// TODO: add client-side throttling for expensive operations
function debounce<T extends (...args: unknown[]) => void>(
  fn: T,
  delay: number
): T {
  // FIXME: loses `this` context when used with class methods
  let timer: ReturnType<typeof setTimeout>;
  return ((...args: unknown[]) => {
    clearTimeout(timer);
    // XXX: magic number, should be configurable
    timer = setTimeout(() => fn(...args), delay);
  }) as T;
}

// HACK: monkey-patching Array prototype for legacy browser support
// SAFETY: prototype pollution risk
// BUG: breaks for-in loops across the entire application
// REVIEW: can we use a polyfill library instead?

// TODO: implement proper error boundary component
// TODO: add telemetry/analytics tracking
// TODO: set up feature flags for gradual rollout
// FIXME: dark mode styles are broken on Safari
// PERF: bundle size is 2.5MB, need code splitting
// NOTE: minimum supported browser versions documented in README
