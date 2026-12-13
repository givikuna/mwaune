import * as fs from "node:fs";
import * as path from "node:path";
import type { IncomingMessage, ServerResponse } from "node:http";
import * as vite from "vite";
import * as svelte from "@sveltejs/vite-plugin-svelte";

const PDFJS_ASSET_DIRS: readonly string[] = ["wasm", "cmaps", "standard_fonts"];

const MIME_BY_EXT: Readonly<Record<string, string>> = {
    ".wasm":  "application/wasm",
    ".js":    "text/javascript; charset=utf-8",
    ".mjs":   "text/javascript; charset=utf-8",
    ".bcmap": "application/octet-stream",
    ".pfb":   "application/octet-stream",
    ".ttf":   "font/ttf",
    ".otf":   "font/otf",
};

const pdfjsAssetsPlugin: () => vite.Plugin = (): vite.Plugin => {
    let projectRoot: string = process.cwd();
    let buildOutDir: string = "dist";

    const pdfjsRoot: () => string = (): string =>
        path.resolve(projectRoot, "node_modules", "pdfjs-dist");

    return {
        name: "mwaune-pdfjs-assets",

        configResolved(resolved: vite.ResolvedConfig): void {
            projectRoot = resolved.root;
            buildOutDir = resolved.build.outDir;
        },

        configureServer(server: vite.ViteDevServer): void {
            server.middlewares.use(
                (
                    req: IncomingMessage,
                    res: ServerResponse,
                    next: vite.Connect.NextFunction,
                ): void => {
                    const rawUrl: string | undefined = req.url;
                    if (!rawUrl || !rawUrl.startsWith("/pdfjs/")) {
                        next();
                        return;
                    }

                    const urlPath: string = rawUrl.split("?")[0] ?? "";
                    const relAfterPrefix: string = urlPath.slice(
                        "/pdfjs/".length,
                    );
                    const slashIdx: number = relAfterPrefix.indexOf("/");
                    if (slashIdx <= 0) {
                        next();
                        return;
                    }

                    const folder: string = relAfterPrefix.slice(0, slashIdx);
                    const rawFile: string = relAfterPrefix.slice(slashIdx + 1);
                    if (!PDFJS_ASSET_DIRS.includes(folder) || !rawFile) {
                        next();
                        return;
                    }

                    let decodedFile: string = "";
                    try {
                        decodedFile = decodeURIComponent(rawFile);
                    } catch {
                        next();
                        return;
                    }

                    const baseDir: string = path.resolve(pdfjsRoot(), folder);
                    const targetFile: string = path.resolve(
                        baseDir,
                        decodedFile,
                    );
                    if (
                        !targetFile.startsWith(`${baseDir}${path.sep}`)
                        || !fs.existsSync(targetFile)
                        || !fs.statSync(targetFile).isFile()
                    ) {
                        next();
                        return;
                    }

                    const ext: string = path.extname(targetFile).toLowerCase();
                    const contentType: string =
                        MIME_BY_EXT[ext] ?? "application/octet-stream";
                    res.setHeader("Content-Type", contentType);
                    fs.createReadStream(targetFile).pipe(res);
                },
            );
        },

        writeBundle(): void {
            const outPdfjsDir: string = path.resolve(
                projectRoot,
                buildOutDir,
                "pdfjs",
            );
            for (const folder of PDFJS_ASSET_DIRS) {
                const srcDir: string = path.resolve(pdfjsRoot(), folder);
                if (!fs.existsSync(srcDir)) {
                    continue;
                }
                const destDir: string = path.resolve(outPdfjsDir, folder);
                fs.mkdirSync(destDir, { recursive: true });
                fs.cpSync(srcDir, destDir, { recursive: true });
            }
        },
    };
};

const config: vite.UserConfig = vite.defineConfig({
    plugins: [svelte.svelte(), pdfjsAssetsPlugin()],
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
