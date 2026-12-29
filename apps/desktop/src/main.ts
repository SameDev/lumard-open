import { createApp } from "vue";
import { createPinia } from "pinia";
import App from "./App.vue";
import AgentPill from "./components/agents/AgentPill.vue";
import { startTheme } from "./composables/useTheme.js";
import "@fontsource-variable/geist";
import "@fontsource/ibm-plex-mono/400.css";
import "@fontsource/ibm-plex-mono/500.css";
import "./theme.css";
import "./style.css";
import "./pages.css";

startTheme();

const isPill = new URLSearchParams(window.location.search).get("mode") === "pill";

createApp(isPill ? AgentPill : App).use(createPinia()).mount("#app");
