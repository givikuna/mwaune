import { mount } from "svelte";
import { getCurrentWindow } from "@tauri-apps/api/window";
import "./styles/global.css";
import "./styles/themes.css";
import App from "./App.svelte";

const target: HTMLElement = document.getElementById("app")!;
const app: Record<string, unknown> = mount(App, { target });

requestAnimationFrame((): void => {
    void getCurrentWindow().show();
});

export default app;
