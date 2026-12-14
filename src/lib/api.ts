import { invoke } from "@tauri-apps/api/core";
import * as O from "fp-ts/Option";
import * as TE from "fp-ts/TaskEither";
import { pipe } from "fp-ts/function";
import {
    decodeBook,
    decodeExtractedMetadata,
    decodeLibraryStatus,
    decodeLoadedLibrary,
    decodeNote,
    decodePushResult,
    decodeSyncTargetStatus,
    encodeAddBookPayload,
    encodeUpdateBookPayload,
    type RawBook,
    type RawExtractedMetadata,
    type RawLibraryStatus,
    type RawLoadedLibrary,
    type RawNote,
    type RawPushResult,
    type RawSyncTargetStatus,
} from "./codecs";
import type {
    AddBookPayload,
    AddNoteParams,
    AppError,
    AutoPullSummary,
    Book,
    BookChapter,
    CitationFormat,
    CompactResult,
    Config,
    ExtractedMetadata,
    GeneratedCitation,
    LibraryStatus,
    LoadedLibrary,
    Note,
    PdfDarkMode,
    Progress,
    PullResult,
    PushResult,
    SyncTargetStatus,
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
) => TE.TaskEither<AppError, LibraryStatus> = (
    newConfig: Config,
): TE.TaskEither<AppError, LibraryStatus> =>
    pipe(
        callTauri<RawLibraryStatus>("save_config", { newConfig }),
        TE.map(decodeLibraryStatus),
    );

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
    libraryId: string,
    payload: AddBookPayload,
) => TE.TaskEither<AppError, Book> = (
    libraryId: string,
    payload: AddBookPayload,
): TE.TaskEither<AppError, Book> =>
    pipe(
        callTauri<RawBook>("add_book", {
            libraryId,
            payload: encodeAddBookPayload(payload),
        }),
        TE.map((raw: RawBook): Book => decodeBook(raw, libraryId)),
    );

export const updateBook: (
    libraryId: string,
    id: string,
    payload: UpdateBookPayload,
) => TE.TaskEither<AppError, Book> = (
    libraryId: string,
    id: string,
    payload: UpdateBookPayload,
): TE.TaskEither<AppError, Book> =>
    pipe(
        callTauri<RawBook>("update_book", {
            libraryId,
            id,
            payload: encodeUpdateBookPayload(payload),
        }),
        TE.map((raw: RawBook): Book => decodeBook(raw, libraryId)),
    );

export const deleteBook: (
    libraryId: string,
    id: string,
) => TE.TaskEither<AppError, void> = (
    libraryId: string,
    id: string,
): TE.TaskEither<AppError, void> =>
    callTauri<void>("delete_book", { libraryId, id });

export const readBookBytes: (
    libraryId: string,
    id: string,
) => TE.TaskEither<AppError, ArrayBuffer> = (
    libraryId: string,
    id: string,
): TE.TaskEither<AppError, ArrayBuffer> =>
    callTauri<ArrayBuffer>("read_book_bytes", { libraryId, id });

export const updateProgress: (
    libraryId: string,
    bookId: string,
    page: number,
    totalUnits: O.Option<number>,
) => TE.TaskEither<AppError, Progress> = (
    libraryId: string,
    bookId: string,
    page: number,
    totalUnits: O.Option<number>,
): TE.TaskEither<AppError, Progress> =>
    callTauri<Progress>("update_progress", {
        libraryId,
        bookId,
        page,
        totalUnits: O.toNullable(totalUnits),
    });

export const setPdfDarkMode: (
    libraryId: string,
    bookId: string,
    mode: PdfDarkMode,
) => TE.TaskEither<AppError, void> = (
    libraryId: string,
    bookId: string,
    mode: PdfDarkMode,
): TE.TaskEither<AppError, void> =>
    callTauri<void>("set_pdf_dark_mode", { libraryId, bookId, mode });

export const getNotes: (
    libraryId: string,
    bookId: string,
) => TE.TaskEither<AppError, readonly Note[]> = (
    libraryId: string,
    bookId: string,
): TE.TaskEither<AppError, readonly Note[]> =>
    pipe(
        callTauri<readonly RawNote[]>("get_notes", { libraryId, bookId }),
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
            libraryId: params.libraryId,
            bookId:    params.bookId,
            page:      params.page,
            quote:     O.toNullable(params.quote),
            text:      params.text,
            color:     params.color,
            rects:     params.rects,
        }),
        TE.map(decodeNote),
    );

export const deleteNote: (
    libraryId: string,
    bookId: string,
    noteId: string,
) => TE.TaskEither<AppError, void> = (
    libraryId: string,
    bookId: string,
    noteId: string,
): TE.TaskEither<AppError, void> =>
    callTauri<void>("delete_note", { libraryId, bookId, noteId });

export const generateCitation: (
    libraryId: string,
    bookId: string,
    format: CitationFormat,
) => TE.TaskEither<AppError, GeneratedCitation> = (
    libraryId: string,
    bookId: string,
    format: CitationFormat,
): TE.TaskEither<AppError, GeneratedCitation> =>
    callTauri<GeneratedCitation>("generate_citation", {
        libraryId,
        bookId,
        format,
    });

export const saveBookCover: (
    libraryId: string,
    bookId: string,
    bytes: Uint8Array,
) => TE.TaskEither<AppError, string> = (
    libraryId: string,
    bookId: string,
    bytes: Uint8Array,
): TE.TaskEither<AppError, string> =>
    callTauri<string>("save_book_cover", {
        libraryId,
        bookId,
        bytes: Array.from(bytes),
    });

export const readBookCover: (
    libraryId: string,
    bookId: string,
) => TE.TaskEither<AppError, ArrayBuffer> = (
    libraryId: string,
    bookId: string,
): TE.TaskEither<AppError, ArrayBuffer> =>
    callTauri<ArrayBuffer>("read_book_cover", { libraryId, bookId });

export const getBookChapters: (
    libraryId: string,
    bookId: string,
) => TE.TaskEither<AppError, readonly BookChapter[]> = (
    libraryId: string,
    bookId: string,
): TE.TaskEither<AppError, readonly BookChapter[]> =>
    callTauri<readonly BookChapter[]>("get_book_chapters", {
        libraryId,
        bookId,
    });

export const detectFilePages: (
    filePath: string,
) => TE.TaskEither<AppError, number> = (
    filePath: string,
): TE.TaskEither<AppError, number> =>
    callTauri<number>("detect_file_pages", { filePath });

export const backfillMissingPages: () => TE.TaskEither<
    AppError,
    readonly LoadedLibrary[]
> = (): TE.TaskEither<AppError, readonly LoadedLibrary[]> =>
    pipe(
        callTauri<readonly RawLoadedLibrary[]>("backfill_missing_pages"),
        TE.map(
            (rawLibs: readonly RawLoadedLibrary[]): readonly LoadedLibrary[] =>
                rawLibs.map(decodeLoadedLibrary),
        ),
    );

export const getAllSyncStatuses: () => TE.TaskEither<
    AppError,
    readonly SyncTargetStatus[]
> = (): TE.TaskEither<AppError, readonly SyncTargetStatus[]> =>
    pipe(
        callTauri<readonly RawSyncTargetStatus[]>("get_all_sync_statuses"),
        TE.map(
            (
                rawStatuses: readonly RawSyncTargetStatus[],
            ): readonly SyncTargetStatus[] =>
                rawStatuses.map(decodeSyncTargetStatus),
        ),
    );

export const getSyncStatus: (
    libraryId?: O.Option<string>,
) => TE.TaskEither<AppError, SyncTargetStatus> = (
    libraryId: O.Option<string> = O.none,
): TE.TaskEither<AppError, SyncTargetStatus> =>
    pipe(
        callTauri<RawSyncTargetStatus>("get_sync_status", {
            libraryId: O.toNullable(libraryId),
        }),
        TE.map(decodeSyncTargetStatus),
    );

export const pushLibrarySync: (
    libraryId?: O.Option<string>,
) => TE.TaskEither<AppError, PushResult> = (
    libraryId: O.Option<string> = O.none,
): TE.TaskEither<AppError, PushResult> =>
    pipe(
        callTauri<RawPushResult>("push_library_sync", {
            libraryId: O.toNullable(libraryId),
        }),
        TE.map(decodePushResult),
    );

export const pullLibrarySync: (
    libraryId?: O.Option<string>,
) => TE.TaskEither<AppError, PullResult> = (
    libraryId: O.Option<string> = O.none,
): TE.TaskEither<AppError, PullResult> =>
    callTauri<PullResult>("pull_library_sync", {
        libraryId: O.toNullable(libraryId),
    });

export const compactLibrarySync: (
    libraryId?: O.Option<string>,
) => TE.TaskEither<AppError, CompactResult> = (
    libraryId: O.Option<string> = O.none,
): TE.TaskEither<AppError, CompactResult> =>
    callTauri<CompactResult>("compact_library_sync", {
        libraryId: O.toNullable(libraryId),
    });

export const setSyncPassword: (
    remoteUrl: string,
    password: string,
) => TE.TaskEither<AppError, void> = (
    remoteUrl: string,
    password: string,
): TE.TaskEither<AppError, void> =>
    callTauri<void>("set_sync_password", { remoteUrl, password });

export const clearSyncPassword: (
    remoteUrl: string,
) => TE.TaskEither<AppError, void> = (
    remoteUrl: string,
): TE.TaskEither<AppError, void> =>
    callTauri<void>("clear_sync_password", { remoteUrl });

export const syncAutoPullLibraries: () => TE.TaskEither<
    AppError,
    AutoPullSummary
> = (): TE.TaskEither<AppError, AutoPullSummary> =>
    callTauri<AutoPullSummary>("sync_auto_pull_libraries");
