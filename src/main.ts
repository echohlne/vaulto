import { mount } from "svelte";
import App from "./App.svelte";
import "./lib/theme.css";

// Disable the default WebView context menu (which shows system share/inspect
// options on Windows and can open dialogs that block the main window).
document.addEventListener('contextmenu', e => e.preventDefault());

const app = mount(App, { target: document.getElementById("app")! });

export default app;
