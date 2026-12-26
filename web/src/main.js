import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-sans/latin-500.css";
import "@fontsource/ibm-plex-sans/latin-600.css";
import "@fontsource/ibm-plex-mono/latin-400.css";
import "@fontsource/ibm-plex-mono/latin-500.css";
import "./tokens.css";
import "./app.css";
import { mount } from "svelte";
import App from "./App.svelte";
import { applyTheme } from "./lib/theme.js";
import { api } from "./lib/api.js";
import { guest, viewer } from "./lib/base.js";

applyTheme();
// Known before anything is drawn. When it cannot be asked the app starts as usual, and the server still refuses.
if (!guest) viewer.readonly = (await api.me().catch(() => null))?.access === "read";
mount(App, { target: /** @type {HTMLElement} */ (document.getElementById("app")) });
