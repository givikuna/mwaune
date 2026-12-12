import { invoke } from "@tauri-apps/api/core";
import * as O from "fp-ts/Option";
import * as TE from "fp-ts/TaskEither";
import { pipe } from "fp-ts/function";
import {
    decodeBook,
    decodeExtractedMetadata,
    decodeLibraryStatus,
    decodeNote,
    encodeAddBookPayload,
    encodeUpdateBookPayload,
    type RawBook,
    type RawExtractedMetadata,
    type RawLibraryStatus,
    type RawNote,
} from "./codecs";
import type {
    AddBookPayload,
    AddNoteParams,
    AppError,
    Book,
    BookChapter,
    CitationFormat,
    Config,
    ExtractedMetadata,
    GeneratedCitation,
    LibraryStatus,
    Note,
    PdfDarkMode,
    Progress,
    UpdateBookPayload,
} from "./types";

const toAppError: (error: unknown) => AppError = (
    error: unknown,
): AppError => ({
    kind:    "Unknown",
    message: error instanceof Error ? error.message : String(error),
});

const callTauri: <T>(
    cmd: string,
    args?: Record<string, unknown>,
) => TE.TaskEither<AppError, T> = <T>(
    cmd: string,
    args?: Record<string, unknown>,
): TE.TaskEither<AppError, T> =>
    TE.tryCatch((): Promise<T> => invoke<T>(cmd, args), toAppError);

export const getLibraryStatus: () => TE.TaskEither<
    AppError,
    LibraryStatus
> = (): TE.TaskEither<AppError, LibraryStatus> =>
    pipe(
        callTauri<RawLibraryStatus>("get_library_status"),
        TE.map(decodeLibraryStatus),
    );

export const openLibrary: (
    folderPath: string,
) => TE.TaskEither<AppError, LibraryStatus> = (
    folderPath: string,
): TE.TaskEither<AppError, LibraryStatus> =>
    pipe(
        callTauri<RawLibraryStatus>("open_library", { folderPath }),
        TE.map(decodeLibraryStatus),
    );

export const saveConfig: (
    newConfig: Config,
) => TE.TaskEither<AppError, Config> = (
    newConfig: Config,
): TE.TaskEither<AppError, Config> =>
    callTauri<Config>("save_config", { newConfig });

export const previewMetadata: (
    filePath: string,
) => TE.TaskEither<AppError, O.Option<ExtractedMetadata>> = (
    filePath: string,
): TE.TaskEither<AppError, O.Option<ExtractedMetadata>> =>
    pipe(
        callTauri<RawExtractedMetadata | null>("preview_metadata", {
            filePath,
        }),

        TE.map(
            (raw: RawExtractedMetadata | null): O.Option<ExtractedMetadata> =>
                raw ? O.some(decodeExtractedMetadata(raw)) : O.none,
        ),
    );

export const addBook: (
    payload: AddBookPayload,
) => TE.TaskEither<AppError, Book> = (
    payload: AddBookPayload,
): TE.TaskEither<AppError, Book> =>
    pipe(
        callTauri<RawBook>("add_book", {
            payload: encodeAddBookPayload(payload),
        }),

        TE.map(decodeBook),
    );

export const updateBook: (
    id: string,
    payload: UpdateBookPayload,
) => TE.TaskEither<AppError, Book> = (
    id: string,
    payload: UpdateBookPayload,
): TE.TaskEither<AppError, Book> =>
    pipe(
        callTauri<RawBook>("update_book", {
            id,
            payload: encodeUpdateBookPayload(payload),
        }),

        TE.map(decodeBook),
    );

export const deleteBook: (id: string) => TE.TaskEither<AppError, void> = (
    id: string,
): TE.TaskEither<AppError, void> => callTauri<void>("delete_book", { id });

export const readBookBytes: (
    id: string,
) => TE.TaskEither<AppError, ArrayBuffer> = (
    id: string,
): TE.TaskEither<AppError, ArrayBuffer> =>
    callTauri<ArrayBuffer>("read_book_bytes", { id });

export const updateProgress: (
    bookId: string,
    page: number,
    totalUnits: O.Option<number>,
) => TE.TaskEither<AppError, Progress> = (
    bookId: string,
    page: number,
    totalUnits: O.Option<number>,
): TE.TaskEither<AppError, Progress> =>
    callTauri<Progress>("update_progress", {
        bookId,
        page,
        totalUnits: O.toNullable(totalUnits),
    });

export const setPdfDarkMode: (
    bookId: string,
    mode: PdfDarkMode,
) => TE.TaskEither<AppError, void> = (
    bookId: string,
    mode: PdfDarkMode,
): TE.TaskEither<AppError, void> =>
    callTauri<void>("set_pdf_dark_mode", { bookId, mode });

export const getNotes: (
    bookId: string,
) => TE.TaskEither<AppError, readonly Note[]> = (
    bookId: string,
): TE.TaskEither<AppError, readonly Note[]> =>
    pipe(
        callTauri<readonly RawNote[]>("get_notes", { bookId }),
        TE.map((rawNotes: readonly RawNote[]): readonly Note[] =>
            rawNotes.map(decodeNote),
        ),
    );

export const addNote: (
    params: AddNoteParams,
) => TE.TaskEither<AppError, Note> = (
    params: AddNoteParams,
): TE.TaskEither<AppError, Note> =>
    pipe(
        callTauri<RawNote>("add_note", {
            bookId: params.bookId,
            page:   params.page,
            quote:  O.toNullable(params.quote),
            text:   params.text,
            color:  params.color,
            rects:  params.rects,
        }),
        TE.map(decodeNote),
    );

export const deleteNote: (
    bookId: string,
    noteId: string,
) => TE.TaskEither<AppError, void> = (
    bookId: string,
    noteId: string,
): TE.TaskEither<AppError, void> =>
    callTauri<void>("delete_note", { bookId, noteId });

export const generateCitation: (
    bookId: string,
    format: CitationFormat,
) => TE.TaskEither<AppError, GeneratedCitation> = (
    bookId: string,
    format: CitationFormat,
): TE.TaskEither<AppError, GeneratedCitation> =>
    callTauri<GeneratedCitation>("generate_citation", { bookId, format });

export const saveBookCover: (
    bookId: string,
    bytes: Uint8Array,
) => TE.TaskEither<AppError, string> = (
    bookId: string,
    bytes: Uint8Array,
): TE.TaskEither<AppError, string> =>
    callTauri<string>("save_book_cover", {
        bookId,
        bytes: Array.from(bytes),
    });

export const readBookCover: (
    bookId: string,
) => TE.TaskEither<AppError, ArrayBuffer> = (
    bookId: string,
): TE.TaskEither<AppError, ArrayBuffer> =>
    callTauri<ArrayBuffer>("read_book_cover", { bookId });

export const getBookChapters: (
    bookId: string,
) => TE.TaskEither<AppError, readonly BookChapter[]> = (
    bookId: string,
): TE.TaskEither<AppError, readonly BookChapter[]> =>
    callTauri<readonly BookChapter[]>("get_book_chapters", { bookId });

export const detectFilePages: (
    filePath: string,
) => TE.TaskEither<AppError, number> = (
    filePath: string,
): TE.TaskEither<AppError, number> =>
    callTauri<number>("detect_file_pages", { filePath });

export const backfillMissingPages: () => TE.TaskEither<
    AppError,
    readonly Book[]
> = (): TE.TaskEither<AppError, readonly Book[]> =>
    pipe(
        callTauri<readonly RawBook[]>("backfill_missing_pages"),
        TE.map((rawBooks: readonly RawBook[]): readonly Book[] =>
            rawBooks.map(decodeBook),
        ),
    );
