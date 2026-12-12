import * as O from "fp-ts/Option";
import type {
    AcademicMetadata,
    AddBookPayload,
    Book,
    BookType,
    Config,
    Contributor,
    ExtractedMetadata,
    FileType,
    HighlightColor,
    HighlightRect,
    LibraryStatus,
    Note,
    PdfDarkMode,
    Progress,
    UpdateBookPayload,
} from "./types";

export interface RawAcademicMetadata {
    readonly institution: string | null;
    readonly doi:         string | null;
    readonly journal:     string | null;
    readonly volume:      string | null;
    readonly issue:       string | null;
    readonly publisher:   string | null;
    readonly isbn:        string | null;
    readonly url:         string | null;
    readonly pages_range: string | null;
}

export interface RawBook {
    readonly id:            string;
    readonly title:         string;
    readonly authors:       readonly string[];
    readonly contributors:  readonly Contributor[];
    readonly genres:        readonly string[];
    readonly language:      string;
    readonly year:          number | null;
    readonly pages:         number | null;
    readonly cover_file:    string | null;
    readonly book_file:     string;
    readonly file_type:     FileType;
    readonly book_type:     BookType;
    readonly read:          boolean;
    readonly progress:      Progress;
    readonly pdf_dark_mode: PdfDarkMode;
    readonly academic_meta: RawAcademicMetadata | null;
}

export interface RawNote {
    readonly id:         string;
    readonly page:       number;
    readonly quote:      string | null;
    readonly text:       string;
    readonly color:      HighlightColor;
    readonly rects:      readonly HighlightRect[];
    readonly created_at: number;
    readonly updated_at: number;
}

export interface RawLibraryStatus {
    readonly config:             Config;
    readonly nix_managed_config: boolean;
    readonly books:              readonly RawBook[];
}

export interface RawExtractedMetadata {
    readonly title:     string | null;
    readonly authors:   readonly string[];
    readonly year:      number | null;
    readonly pages:     number | null;
    readonly file_type: FileType;
}

const decodeAcademic = (raw: RawAcademicMetadata): AcademicMetadata => ({
    institution: O.fromNullable(raw.institution),
    doi:         O.fromNullable(raw.doi),
    journal:     O.fromNullable(raw.journal),
    volume:      O.fromNullable(raw.volume),
    issue:       O.fromNullable(raw.issue),
    publisher:   O.fromNullable(raw.publisher),
    isbn:        O.fromNullable(raw.isbn),
    url:         O.fromNullable(raw.url),
    pages_range: O.fromNullable(raw.pages_range),
});

const encodeAcademic = (meta: AcademicMetadata): RawAcademicMetadata => ({
    institution: O.toNullable(meta.institution),
    doi:         O.toNullable(meta.doi),
    journal:     O.toNullable(meta.journal),
    volume:      O.toNullable(meta.volume),
    issue:       O.toNullable(meta.issue),
    publisher:   O.toNullable(meta.publisher),
    isbn:        O.toNullable(meta.isbn),
    url:         O.toNullable(meta.url),
    pages_range: O.toNullable(meta.pages_range),
});

export const decodeBook = (raw: RawBook): Book => ({
    id:            raw.id,
    title:         raw.title,
    authors:       raw.authors,
    contributors:  raw.contributors ?? [],
    genres:        raw.genres,
    language:      raw.language,
    year:          O.fromNullable(raw.year),
    pages:         O.fromNullable(raw.pages),
    cover_file:    O.fromNullable(raw.cover_file),
    book_file:     raw.book_file,
    file_type:     raw.file_type,
    book_type:     raw.book_type,
    read:          raw.read,
    progress:      raw.progress,
    pdf_dark_mode: raw.pdf_dark_mode ?? "default",
    academic_meta: raw.academic_meta
        ? O.some(decodeAcademic(raw.academic_meta))
        : O.none,
});

export const decodeNote = (raw: RawNote): Note => ({
    id:         raw.id,
    page:       raw.page,
    quote:      O.fromNullable(raw.quote),
    text:       raw.text,
    color:      raw.color,
    rects:      raw.rects ?? [],
    created_at: raw.created_at,
    updated_at: raw.updated_at,
});

export const decodeLibraryStatus = (raw: RawLibraryStatus): LibraryStatus => ({
    config:             raw.config,
    nix_managed_config: raw.nix_managed_config,
    books:              raw.books.map(decodeBook),
});

export const decodeExtractedMetadata = (
    raw: RawExtractedMetadata,
): ExtractedMetadata => ({
    title:     O.fromNullable(raw.title),
    authors:   raw.authors,
    year:      O.fromNullable(raw.year),
    pages:     O.fromNullable(raw.pages),
    file_type: raw.file_type,
});

export const encodeAddBookPayload = (payload: AddBookPayload) => ({
    file_path:         payload.file_path,
    cover_source_path: O.toNullable(payload.cover_source_path),
    title:             payload.title,
    authors:           payload.authors,
    contributors:      payload.contributors,
    genres:            payload.genres,
    language:          payload.language,
    year:              O.toNullable(payload.year),
    pages:             O.toNullable(payload.pages),
    book_type:         payload.book_type,
    academic_meta:     O.toNullable(
        O.map(encodeAcademic)(payload.academic_meta),
    ),
});

const encodePatchEntry = <T, R>(
    key: string,
    patch: O.Option<O.Option<T>>,
    mapper: (v: T) => R,
): Record<string, R | null> =>
    O.isNone(patch)
        ? {}
        : {
              [key]: O.isSome(patch.value) ? mapper(patch.value.value) : null,
          };

export const encodeUpdateBookPayload: (
    payload: UpdateBookPayload,
) => Record<string, unknown> = (
    payload: UpdateBookPayload,
): Record<string, unknown> => ({
    title:        O.toNullable(payload.title),
    authors:      O.toNullable(payload.authors),
    contributors: O.toNullable(payload.contributors),
    genres:       O.toNullable(payload.genres),
    language:     O.toNullable(payload.language),
    book_type:    O.toNullable(payload.book_type),
    read:         O.toNullable(payload.read),
    progress:     O.toNullable(payload.progress),
    ...encodePatchEntry("year", payload.year, (n: number): number => n),
    ...encodePatchEntry("pages", payload.pages, (n: number): number => n),
    ...encodePatchEntry("academic_meta", payload.academic_meta, encodeAcademic),
    ...encodePatchEntry(
        "cover_source_path",
        payload.cover_source_path,
        (p: string): string => p,
    ),
});
