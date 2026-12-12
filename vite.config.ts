import * as vite from "vite";
import * as svelte from "@sveltejs/vite-plugin-svelte";

const config: vite.UserConfig = vite.defineConfig({
    plugins: [svelte.svelte()],
    server:  {
        host:       "127.0.0.1",
        port:       5173,
        strictPort: true,
    },
    optimizeDeps: {
        include: ["fp-ts", "fuse.js", "pdfjs-dist/legacy/build/pdf.mjs"],
    },
    build: {
        rollupOptions: {
            output: {
                manualChunks(id: string): string | undefined {
                    if (id.includes("pdfjs-dist")) {
                        return "pdfjs";
                    }
                    return undefined;
                },
            },
        },
    },
});

export default config;
