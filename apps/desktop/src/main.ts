import { createApp } from "vue";
import { createPinia } from "pinia";
import App from "./App.vue";
import AgentPill from "./components/agents/AgentPill.vue";
import "@fortawesome/fontawesome-free/css/all.min.css";
import "@fontsource-variable/space-grotesk";
import "@fontsource/fira-sans/400.css";
import "@fontsource/fira-sans/500.css";
import "@fontsource/fira-sans/600.css";
import "@fontsource/space-mono/400.css";
import "@fontsource/space-mono/700.css";
import "./style.css";
import "./pages.css";

const isPill = new URLSearchParams(window.location.search).get("mode") === "pill";

createApp(isPill ? AgentPill : App).use(createPinia()).mount("#app");
