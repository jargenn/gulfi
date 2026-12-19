import { svelte } from "@sveltejs/vite-plugin-svelte";

import { defineConfig } from "vite-plus";

// https://viteplus.dev/
export default defineConfig({
    plugins: [svelte()],
    lint: {
        options: {
            typeAware: true,
            typeCheck: true,
        },
    },
});
