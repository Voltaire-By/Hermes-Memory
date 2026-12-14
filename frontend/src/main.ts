import { mount } from "svelte";
import App from "./App.svelte";
import "./app.css";
import { initTheme } from "./lib/theme.svelte";

// Apply the stored theme before first paint (no flash of default).
initTheme();

const target = document.getElementById("app");
if (!target) throw new Error("#app element missing");

export default mount(App, { target });
