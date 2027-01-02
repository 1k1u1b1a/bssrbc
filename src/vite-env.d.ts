/// <reference types="vite/client" />

interface WebViewMessageEvent extends MessageEvent {
  data: unknown;
}

interface WebViewBridge {
  postMessage(message: unknown): void;
  addEventListener(type: 'message', listener: (event: WebViewMessageEvent) => void): void;
  removeEventListener(type: 'message', listener: (event: WebViewMessageEvent) => void): void;
}

interface Window {
  chrome?: {
    webview?: WebViewBridge;
  };
}
