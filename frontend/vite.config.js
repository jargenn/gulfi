import { svelte } from "@sveltejs/vite-plugin-svelte";

import { defineConfig } from "vite-plus";

const workspaceRootPlugin = {
  name: "sv-agentation-workspace-root",
  config(_, { command }) {
    return {
      define: {
        __SV_AGENTATION_WORKSPACE_ROOT__: JSON.stringify(
          command === "serve" ? import.meta.dirname : "",
        ),
      },
    };
  },
};

// https://viteplus.dev/
export default defineConfig({
  plugins: [svelte(), workspaceRootPlugin],
  server: {
    proxy: {
      "/api": {
        target: process.env.GULFI_BACKEND_URL || "http://127.0.0.1:3000",
        changeOrigin: true,
        secure: false,
      },
    },
  },
  lint: {
    options: {
      typeAware: true,
      typeCheck: true,
    },
  },
});
