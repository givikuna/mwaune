export type PdfJsModule = typeof import("pdfjs-dist/legacy/build/pdf.mjs");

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
