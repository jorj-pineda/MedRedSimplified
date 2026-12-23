import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";
import tauriConfig from "./src-tauri/tauri.conf.json" with { type: "json" };

export default defineConfig({
  plugins: [react()],
  // Keep Rust compiler errors visible in the `tauri dev` terminal.
  clearScreen: false,
  server: {
    // Must match build.devUrl in src-tauri/tauri.conf.json.
    port: 1420,
    strictPort: true,
    // On desktop, Tauri loads devUrl directly and does not apply devCsp itself.
    headers: { "Content-Security-Policy": tauriConfig.app.security.devCsp },
    watch: { ignored: ["**/src-tauri/**"] },
  },
});
