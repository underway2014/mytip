import { createApp } from "vue";
import "./style.css";

const params = new URLSearchParams(location.search);
const stage = params.has("stage");
if (stage) document.documentElement.classList.add("scene-stage");
const view = stage
  ? import("./scenes/StageView.vue")
  : params.has("welcome")
    ? import("./WelcomeNotice.vue")
    : window.__MYTIP_CENTER__
      ? import("./CenterNotice.vue")
      : params.has("settings")
        ? import("./SettingsView.vue")
        : import("./App.vue");
view.then(({ default: component }) => createApp(component).mount("#app"));
