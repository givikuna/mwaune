import * as pdfjsLib from "pdfjs-dist/legacy/build/pdf.mjs";

import type { PDFDocumentProxy, PDFPageProxy } from "pdfjs-dist";
import type { CalmPageContent } from "./types";

interface PositionedRun {
    readonly text:   string;
    readonly y:      number;
    readonly height: number;
    readonly hasEol: boolean;
}

interface PdfImageObject {
    readonly width:   number;
    readonly height:  number;
    readonly data?:   Uint8ClampedArray;
    readonly kind?:   number;
    readonly bitmap?: ImageBitmap;
}

export const groupRunsToParagraphs: (
    runs: readonly PositionedRun[],
) => readonly string[] = (
    runs: readonly PositionedRun[],
): readonly string[] => {
    interface Acc {
        readonly paragraphs: readonly string[];
        readonly current:    string;
        readonly prevY:      number | null;
        readonly prevHeight: number;
    }

    const initial: Acc = {
        paragraphs: [],
        current:    "",
        prevY:      null,
        prevHeight: 12,
    };

    const reduced: Acc = runs.reduce<Acc>(
        (acc: Acc, run: PositionedRun): Acc => {
            const trimmed: string = run.text.trim();
            if (!trimmed) {
                return acc;
            }

            const yDelta: number =
                acc.prevY === null ? 0 : Math.abs(acc.prevY - run.y);
            const lineH: number = Math.max(8, run.height || acc.prevHeight);
            const isParagraphBreak: boolean =
                acc.current.length > 0 && yDelta > lineH * 1.65;

            if (isParagraphBreak) {
                return {
                    paragraphs: [...acc.paragraphs, acc.current.trim()],
                    current:    trimmed,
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
                paragraphs: acc.paragraphs,
                current:    joined,
                prevY:      run.y,
                prevHeight: lineH,
            };
        },
        initial,
    );

    return reduced.current.trim().length > 0
        ? [...reduced.paragraphs, reduced.current.trim()]
        : reduced.paragraphs;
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

            return [
                {
                    text:   typed.str,
                    y:      typed.transform[5] ?? 0,
                    height: typed.height ?? 12,
                    hasEol: Boolean(typed.hasEOL),
                },
            ];
        },
    );

    const paragraphs: readonly string[] = groupRunsToParagraphs(runs);
    const images: readonly string[] = await extractPageImages(page);

    return {
        page: pageNum,
        paragraphs,
        images,
    };
};
