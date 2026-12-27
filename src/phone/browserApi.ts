// The phone's browser commands: the page runs on the PC, the phone gets a picture and sends touches.
// Used by BrowserScreen; in a plain browser during development a drawn picture stands in.
import { invoke } from "@tauri-apps/api/core";

export interface PhonePage {
  id: string;
  url: string;
  title: string;
}

export interface PhoneView {
  image: string;
  width: number;
  height: number;
  url: string;
  title: string;
}

export type PhoneTouch =
  | { kind: "tap"; x: number; y: number }
  | { kind: "scroll"; x: number; y: number; dy: number }
  | { kind: "text"; text: string }
  | { kind: "key"; key: "Enter" | "Backspace" | "Tab" | "Escape" };

export type PhoneGo = "go" | "reload" | "back" | "forward";

const real = {
  list: (owner: string) => invoke<PhonePage[]>("browser_phone_list", { owner }),
  open: (owner: string, url: string) => invoke<string>("browser_phone_open", { owner, url }),
  view: (id: string) => invoke<PhoneView>("browser_phone_view", { id }),
  touch: (id: string, action: PhoneTouch) => invoke<void>("browser_phone_touch", { id, action }),
  go: (id: string, action: PhoneGo, url: string | null, root: string | null) =>
    invoke<void>("browser_go", { id, action, url, root }),
};

let mockUrl = "http://localhost:5173/";

const MOCK_SVG =
  '<svg xmlns="http://www.w3.org/2000/svg" width="800" height="600"><rect width="800" height="600" fill="white"/>' +
  '<rect x="40" y="40" width="720" height="80" fill="gainsboro"/>' +
  '<text x="60" y="90" font-size="32" fill="black">Mock page</text></svg>';

const mock: typeof real = {
  list: async () => [{ id: "mock", url: mockUrl, title: "Mock page" }],
  open: async (_owner, url) => {
    mockUrl = url;
    return "mock";
  },
  view: async () => ({
    image: `data:image/svg+xml;charset=utf-8,${encodeURIComponent(MOCK_SVG)}`,
    width: 800,
    height: 600,
    url: mockUrl,
    title: "Mock page",
  }),
  touch: async () => {},
  go: async (_id, _action, url) => {
    if (url) mockUrl = url;
  },
};

export const browserApi: typeof real = !import.meta.env.DEV || "__TAURI_INTERNALS__" in window ? real : mock;
