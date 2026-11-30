import { createApp } from "vue";
import "./style.css";

const view = window.__MYTIP_CENTER__
  ? import("./CenterNotice.vue")
  : new URLSearchParams(location.search).has("settings")
    ? import("./SettingsView.vue")
    : import("./App.vue");
view.then(({ default: component }) => createApp(component).mount("#app"));
