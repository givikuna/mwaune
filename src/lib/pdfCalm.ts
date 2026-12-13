import type { PDFDocumentProxy, PDFPageProxy } from "pdfjs-dist";
import { loadPdfJs, type PdfJsModule } from "./pdfjs";
import type { CalmBlock, CalmPageContent } from "./types";

export interface PositionedRun {
    readonly text:     string;
    readonly y:        number;
    readonly height:   number;
    readonly fontSize: number;
    readonly hasEol:   boolean;
}

interface WeightedSize {
    readonly size:   number;
    readonly weight: number;
}

interface BlockAcc {
    readonly blocks:     readonly CalmBlock[];
    readonly current:    string;
    readonly currentLvl: 1 | 2 | 3 | null;
    readonly prevY:      number | null;
    readonly prevHeight: number;
}

interface PdfImageObject {
    readonly width:   number;
    readonly height:  number;
    readonly data?:   Uint8ClampedArray;
    readonly kind?:   number;
    readonly bitmap?: ImageBitmap;
}

const MAX_HEADING_CHARS: number = 180;

export const computeMedianFontSize: (
    runs: readonly PositionedRun[],
) => number = (runs: readonly PositionedRun[]): number => {
    const weighted: readonly WeightedSize[] = runs
        .map((run: PositionedRun): WeightedSize => ({
            size:   run.fontSize > 0 ? run.fontSize : run.height,
            weight: run.text.trim().length,
        }))
        .filter(
            (entry: WeightedSize): boolean =>
                entry.size > 0 && entry.weight > 0,
        )
        .sort((a: WeightedSize, b: WeightedSize): number => a.size - b.size);

    const totalWeight: number = weighted.reduce<number>(
        (sum: number, entry: WeightedSize): number => sum + entry.weight,
        0,
    );

    if (totalWeight === 0) {
        return 12;
    }

    const halfWeight: number = totalWeight / 2;

    interface MedianState {
        readonly cumulative: number;
        readonly median:     number | null;
    }

    const found: MedianState = weighted.reduce<MedianState>(
        (state: MedianState, entry: WeightedSize): MedianState => {
            const nextCum: number = state.cumulative + entry.weight;
            return state.median !== null
                ? { cumulative: nextCum, median: state.median }
                : nextCum >= halfWeight
                  ? { cumulative: nextCum, median: entry.size }
                  : { cumulative: nextCum, median: null };
        },
        { cumulative: 0, median: null },
    );

    const lastEntry: WeightedSize | undefined = weighted[weighted.length - 1];
    return found.median ?? lastEntry?.size ?? 12;
};

export const classifyHeadingLevel: (
    fontSize: number,
    medianSize: number,
) => 1 | 2 | 3 | null = (
    fontSize: number,
    medianSize: number,
): 1 | 2 | 3 | null => {
    if (medianSize <= 0 || fontSize <= 0) {
        return null;
    }
    const ratio: number = fontSize / medianSize;
    return ratio >= 1.55 ? 1 : ratio >= 1.3 ? 2 : ratio >= 1.14 ? 3 : null;
};

const toCalmBlock: (text: string, level: 1 | 2 | 3 | null) => CalmBlock = (
    text: string,
    level: 1 | 2 | 3 | null,
): CalmBlock =>
    level !== null && text.length <= MAX_HEADING_CHARS
        ? { kind: "heading", level, text }
        : { kind: "paragraph", text };

export const groupRunsToBlocks: (
    runs: readonly PositionedRun[],
) => readonly CalmBlock[] = (
    runs: readonly PositionedRun[],
): readonly CalmBlock[] => {
    const medianSize: number = computeMedianFontSize(runs);

    const initial: BlockAcc = {
        blocks:     [],
        current:    "",
        currentLvl: null,
        prevY:      null,
        prevHeight: medianSize,
    };

    const reduced: BlockAcc = runs.reduce<BlockAcc>(
        (acc: BlockAcc, run: PositionedRun): BlockAcc => {
            const trimmed: string = run.text.trim();
            if (!trimmed) {
                return acc;
            }

            const runSize: number =
                run.fontSize > 0 ? run.fontSize : run.height;
            const runLvl: 1 | 2 | 3 | null = classifyHeadingLevel(
                runSize,
                medianSize,
            );
            const yDelta: number =
                acc.prevY === null ? 0 : Math.abs(acc.prevY - run.y);
            const lineH: number = Math.max(8, runSize || acc.prevHeight);
            const isBlockBreak: boolean =
                acc.current.length > 0
                && (yDelta > lineH * 1.65 || runLvl !== acc.currentLvl);

            if (isBlockBreak) {
                const flushed: CalmBlock = toCalmBlock(
                    acc.current.trim(),
                    acc.currentLvl,
                );
                return {
                    blocks:     [...acc.blocks, flushed],
                    current:    trimmed,
                    currentLvl: runLvl,
                    prevY:      run.y,
                    prevHeight: lineH,
                };
            }

            const joined: string =
                acc.current.length === 0
                    ? trimmed
                    : acc.current.endsWith("-")
                      ? `${acc.current.slice(0, -1)}${trimmed}`
                      : `${acc.current} ${trimmed}`;

            return {
                blocks:     acc.blocks,
                current:    joined,
                currentLvl: acc.current.length === 0 ? runLvl : acc.currentLvl,
                prevY:      run.y,
                prevHeight: lineH,
            };
        },
        initial,
    );

    const tail: string = reduced.current.trim();
    return tail.length > 0
        ? [...reduced.blocks, toCalmBlock(tail, reduced.currentLvl)]
        : reduced.blocks;
};

const resolvePdfObject: (
    page: PDFPageProxy,
    name: string,
) => Promise<PdfImageObject | null> = (
    page: PDFPageProxy,
    name: string,
): Promise<PdfImageObject | null> =>
    new Promise<PdfImageObject | null>(
        (resolve: (val: PdfImageObject | null) => void): void => {
            const timer: ReturnType<typeof setTimeout> = setTimeout(
                (): void => resolve(null),
                500,
            );
            const finish: (obj: unknown) => void = (obj: unknown): void => {
                clearTimeout(timer);
                resolve(
                    obj && typeof obj === "object"
                        ? (obj as PdfImageObject)
                        : null,
                );
            };

            try {
                if (page.objs.has(name)) {
                    page.objs.get(name, finish);
                } else if (page.commonObjs.has(name)) {
                    page.commonObjs.get(name, finish);
                } else {
                    clearTimeout(timer);
                    resolve(null);
                }
            } catch {
                clearTimeout(timer);
                resolve(null);
            }
        },
    );

const imageObjectToDataUrl: (obj: PdfImageObject) => string | null = (
    obj: PdfImageObject,
): string | null => {
    if (obj.width < 24 || obj.height < 24) {
        return null;
    }

    const canvas: HTMLCanvasElement = document.createElement("canvas");
    canvas.width = obj.width;
    canvas.height = obj.height;
    const ctx: CanvasRenderingContext2D | null = canvas.getContext("2d");
    if (!ctx) {
        return null;
    }

    if (obj.bitmap) {
        ctx.drawImage(obj.bitmap, 0, 0);
        return canvas.toDataURL("image/png");
    }

    if (!obj.data) {
        return null;
    }

    const pixelCount: number = obj.width * obj.height;
    const rgba: Uint8ClampedArray<ArrayBuffer> = new Uint8ClampedArray(
        pixelCount * 4,
    );

    if (obj.data.length === pixelCount * 4) {
        rgba.set(obj.data);
    } else if (obj.data.length === pixelCount * 3) {
        for (
            let i: number = 0, j: number = 0;
            i < obj.data.length;
            i += 3, j += 4
        ) {
            rgba[j] = obj.data[i] ?? 0;
            rgba[j + 1] = obj.data[i + 1] ?? 0;
            rgba[j + 2] = obj.data[i + 2] ?? 0;
            rgba[j + 3] = 255;
        }
    } else if (obj.data.length === pixelCount) {
        for (
            let i: number = 0, j: number = 0;
            i < obj.data.length;
            i += 1, j += 4
        ) {
            const v: number = obj.data[i] ?? 0;
            rgba[j] = v;
            rgba[j + 1] = v;
            rgba[j + 2] = v;
            rgba[j + 3] = 255;
        }
    } else {
        return null;
    }

    const imgData: ImageData = new ImageData(rgba, obj.width, obj.height);
    ctx.putImageData(imgData, 0, 0);
    return canvas.toDataURL("image/png");
};

const extractPageImages: (
    page: PDFPageProxy,
) => Promise<readonly string[]> = async (
    page: PDFPageProxy,
): Promise<readonly string[]> => {
    const pdfjsLib: PdfJsModule = await loadPdfJs();
    const opList: {
        readonly fnArray:   readonly number[];
        readonly argsArray: readonly unknown[];
    } = await page.getOperatorList();

    const seenNames: Set<string> = new Set<string>();
    const urls: string[] = [];

    for (let i: number = 0; i < opList.fnArray.length; i += 1) {
        const fn: number | undefined = opList.fnArray[i];
        const args: unknown = opList.argsArray[i];

        if (
            fn === pdfjsLib.OPS.paintImageXObject
            && Array.isArray(args)
            && typeof args[0] === "string"
        ) {
            const imgName: string = args[0];
            if (seenNames.has(imgName)) {
                continue;
            }
            seenNames.add(imgName);

            const obj: PdfImageObject | null = await resolvePdfObject(
                page,
                imgName,
            );
            const dataUrl: string | null = obj
                ? imageObjectToDataUrl(obj)
                : null;
            if (dataUrl) {
                urls.push(dataUrl);
            }
        } else if (
            fn === pdfjsLib.OPS.paintInlineImageXObject
            && Array.isArray(args)
            && args[0]
            && typeof args[0] === "object"
        ) {
            const dataUrl: string | null = imageObjectToDataUrl(
                args[0] as PdfImageObject,
            );
            if (dataUrl) {
                urls.push(dataUrl);
            }
        }
    }

    return urls;
};

export const extractCalmPage: (
    doc: PDFDocumentProxy,
    pageNum: number,
) => Promise<CalmPageContent> = async (
    doc: PDFDocumentProxy,
    pageNum: number,
): Promise<CalmPageContent> => {
    const page: PDFPageProxy = await doc.getPage(pageNum);
    const textContent: Awaited<ReturnType<PDFPageProxy["getTextContent"]>> =
        await page.getTextContent();

    const runs: readonly PositionedRun[] = textContent.items.flatMap(
        (item: unknown): readonly PositionedRun[] => {
            if (
                !item
                || typeof item !== "object"
                || !("str" in item)
                || !("transform" in item)
            ) {
                return [];
            }

            const typed: {
                readonly str:       string;
                readonly transform: readonly number[];
                readonly height?:   number;
                readonly hasEOL?:   boolean;
            } = item as {
                readonly str:       string;
                readonly transform: readonly number[];
                readonly height?:   number;
                readonly hasEOL?:   boolean;
            };

            const scaleX: number = Math.hypot(
                typed.transform[0] ?? 0,
                typed.transform[1] ?? 0,
            );
            const scaleY: number = Math.hypot(
                typed.transform[2] ?? 0,
                typed.transform[3] ?? 0,
            );
            const fontSize: number =
                scaleY > 0
                    ? scaleY
                    : scaleX > 0
                      ? scaleX
                      : (typed.height ?? 12);

            return [
                {
                    text:   typed.str,
                    y:      typed.transform[5] ?? 0,
                    height:
                        typed.height && typed.height > 0
                            ? typed.height
                            : fontSize,
                    fontSize,
                    hasEol: Boolean(typed.hasEOL),
                },
            ];
        },
    );

    const blocks: readonly CalmBlock[] = groupRunsToBlocks(runs);
    const images: readonly string[] = await extractPageImages(page);

    return {
        page: pageNum,
        blocks,
        images,
    };
};
