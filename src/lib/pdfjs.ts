export type PdfJsModule = typeof import("pdfjs-dist/legacy/build/pdf.mjs");
export type PdfLoadingTask = ReturnType<PdfJsModule["getDocument"]>;

interface WorkerUrlModule {
    readonly default: string;
}

let cachedPdfJsPromise: Promise<PdfJsModule> | null = null;

const initPdfJs: () => Promise<PdfJsModule> =
    async (): Promise<PdfJsModule> => {
        const [pdfjsLib, workerMod]: readonly [PdfJsModule, WorkerUrlModule] =
            await Promise.all([
                import("pdfjs-dist/legacy/build/pdf.mjs"),
                import("pdfjs-dist/legacy/build/pdf.worker.min.mjs?url"),
            ]);

        pdfjsLib.GlobalWorkerOptions.workerSrc = workerMod.default;
        return pdfjsLib;
    };

export const loadPdfJs: () => Promise<PdfJsModule> =
    (): Promise<PdfJsModule> => {
        if (cachedPdfJsPromise === null) {
            cachedPdfJsPromise = initPdfJs().catch((err: unknown): never => {
                cachedPdfJsPromise = null;
                throw err;
            });
        }
        return cachedPdfJsPromise;
    };

const buildPdfAssetUrl: (folder: string) => string = (
    folder: string,
): string => {
    const rawBase: string = import.meta.env.BASE_URL;
    const base: string = rawBase.endsWith("/") ? rawBase : `${rawBase}/`;
    return new URL(`${base}pdfjs/${folder}/`, window.location.origin).href;
};

export const openPdfDocument: (
    bytes: ArrayBuffer,
) => Promise<PdfLoadingTask> = async (
    bytes: ArrayBuffer,
): Promise<PdfLoadingTask> => {
    const pdfjsLib: PdfJsModule = await loadPdfJs();
    return pdfjsLib.getDocument({
        data:                new Uint8Array(bytes),
        wasmUrl:             buildPdfAssetUrl("wasm"),
        cMapUrl:             buildPdfAssetUrl("cmaps"),
        cMapPacked:          true,
        standardFontDataUrl: buildPdfAssetUrl("standard_fonts"),
    });
};
