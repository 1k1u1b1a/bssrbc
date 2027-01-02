export function hasWebView(): boolean {
  return typeof window !== 'undefined' && Boolean(window.chrome?.webview);
}

export function postToHost(message: unknown): void {
  window.chrome?.webview?.postMessage(message);
}
