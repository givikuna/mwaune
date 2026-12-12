import * as O from "fp-ts/Option";
import type { HighlightColor, HighlightRect, Note } from "./types";

export interface RectLike {
    readonly left:   number;
    readonly top:    number;
    readonly width:  number;
    readonly height: number;
}

export interface HighlightStyle {
    readonly fill:   string;
    readonly border: string;
}

export const HIGHLIGHT_STYLES: Readonly<
    Record<HighlightColor, HighlightStyle>
> = {
    yellow: { fill: "rgba(216, 166, 87, 0.30)", border: "#d8a657" },
    green:  { fill: "rgba(126, 169, 155, 0.30)", border: "#7ea99b" },
    blue:   { fill: "rgba(147, 164, 176, 0.32)", border: "#93a4b0" },
    pink:   { fill: "rgba(211, 134, 155, 0.30)", border: "#d3869b" },
    orange: { fill: "rgba(169, 82, 40, 0.32)", border: "#a95228" },
    red:    { fill: "rgba(232, 106, 98, 0.30)", border: "#e86a62" },
};

const clamp01: (v: number) => number = (v: number): number =>
    Math.max(0, Math.min(1, v));

export const normalizeClientRects = (
    clientRects: readonly RectLike[],
    pageRect: RectLike,
): readonly HighlightRect[] => {
    if (pageRect.width <= 0 || pageRect.height <= 0) return [];

    return clientRects
        .map((r): HighlightRect => {
            const x1: number = clamp01(
                (r.left - pageRect.left) / pageRect.width,
            );
            const y1: number = clamp01(
                (r.top - pageRect.top) / pageRect.height,
            );
            const x2: number = clamp01(
                (r.left + r.width - pageRect.left) / pageRect.width,
            );
            const y2: number = clamp01(
                (r.top + r.height - pageRect.top) / pageRect.height,
            );

            return {
                x:      x1,
                y:      y1,
                width:  x2 - x1,
                height: y2 - y1,
            };
        })
        .filter((r) => r.width >= 0.002 && r.height >= 0.002);
};

export const mergeLineRects = (
    rects: readonly HighlightRect[],
): readonly HighlightRect[] => {
    const sorted: ReadonlyArray<HighlightRect> = [...rects].sort((a, b) =>
        Math.abs(a.y - b.y) > 0.004 ? a.y - b.y : a.x - b.x,
    );

    return sorted.reduce<readonly HighlightRect[]>((acc, cur) => {
        const prev: HighlightRect | undefined = acc[acc.length - 1];
        if (!prev) return [cur];

        const prevBottom: number = prev.y + prev.height;
        const curBottom: number = cur.y + cur.height;
        const vOverlap: number =
            Math.min(prevBottom, curBottom) - Math.max(prev.y, cur.y);
        const minH: number = Math.min(prev.height, cur.height);
        const sameLine: boolean = minH > 0 && vOverlap / minH >= 0.55;
        const closeHoriz: boolean = cur.x <= prev.x + prev.width + 0.012;

        if (!sameLine || !closeHoriz) return [...acc, cur];

        const mergedX: number = Math.min(prev.x, cur.x);
        const mergedY: number = Math.min(prev.y, cur.y);
        const mergedRight: number = Math.max(
            prev.x + prev.width,
            cur.x + cur.width,
        );
        const mergedBottom: number = Math.max(prevBottom, curBottom);

        return [
            ...acc.slice(0, -1),
            {
                x:      mergedX,
                y:      mergedY,
                width:  mergedRight - mergedX,
                height: mergedBottom - mergedY,
            },
        ];
    }, []);
};

export const notesForPage: (
    notes: readonly Note[],
    page: number,
) => readonly Note[] = (
    notes: readonly Note[],
    page: number,
): readonly Note[] => notes.filter((n) => n.page === page);

export const sortNotesByPage: (notes: readonly Note[]) => readonly Note[] = (
    notes: readonly Note[],
): readonly Note[] =>
    [...notes].sort((a, b) =>
        a.page !== b.page ? a.page - b.page : a.created_at - b.created_at,
    );

export const findNoteAtPoint: (
    notes: readonly Note[],
    page: number,
    nx: number,
    ny: number,
) => O.Option<Note> = (
    notes: readonly Note[],
    page: number,
    nx: number,
    ny: number,
): O.Option<Note> => {
    const hit = notesForPage(notes, page)
        .slice()
        .reverse()
        .find((note: Note): boolean =>
            note.rects.some(
                (r: HighlightRect) =>
                    nx >= r.x
                    && nx <= r.x + r.width
                    && ny >= r.y
                    && ny <= r.y + r.height,
            ),
        );

    return O.fromNullable(hit);
};
