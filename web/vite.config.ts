import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// The dev server forwards every /api request to the Rust backend on port 3000,
// so the browser only ever talks to one origin (no CORS setup needed).
export default defineConfig({
  plugins: [react()],
  server: {
    proxy: {
      "/api": {
        target: "http://127.0.0.1:3000",
        changeOrigin: true,
      },
    },
  },
});
