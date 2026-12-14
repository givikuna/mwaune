<script lang="ts">
    import { onMount } from "svelte";
    import * as E from "fp-ts/Either";
    import * as O from "fp-ts/Option";
    import {
        compactLibrarySync,
        getAllSyncStatuses,
        getLibraryStatus,
        pullLibrarySync,
        pushLibrarySync,
        setSyncPassword,
    } from "../lib/api";
    import {
        applyLibraryStatus,
        clearLibraryDirty,
        dirtyLibraries,
        librarySummaries,
    } from "../lib/stores";
    import { formatBytes } from "../lib/utils";
    import type {
        AppError,
        CompactResult,
        LibraryStatus,
        LibrarySummary,
        PullResult,
        PushResult,
        SyncTargetStatus,
    } from "../lib/types";

    interface Props {
        readonly onClose: () => void;
    }

    let { onClose }: Props = $props();

    let statuses: readonly SyncTargetStatus[] = $state<
        readonly SyncTargetStatus[]
    >([]);
    let isLoadingStatuses: boolean = $state<boolean>(true);
    let busyLibraryId: string | null = $state<string | null>(null);
    let busyAction: "push" | "pull" | "secret" | "compact" | null = $state<
        "push" | "pull" | "secret" | "compact" | null
    >(null);
    let confirmingCompactLibId: string | null = $state<string | null>(null);
    let lastPushByLib: Readonly<Record<string, PushResult>> = $state<
        Readonly<Record<string, PushResult>>
    >({});
    let lastPullByLib: Readonly<Record<string, PullResult>> = $state<
        Readonly<Record<string, PullResult>>
    >({});
    let lastCompactByLib: Readonly<Record<string, CompactResult>> = $state<
        Readonly<Record<string, CompactResult>>
    >({});
    let errorByLib: Readonly<Record<string, string>> = $state<
        Readonly<Record<string, string>>
    >({});
    let passwordDraftByLib: Readonly<Record<string, string>> = $state<
        Readonly<Record<string, string>>
    >({});
    let copiedPrLibId: string | null = $state<string | null>(null);
    let globalError: string | null = $state<string | null>(null);

    const summaryById: (id: string) => LibrarySummary | undefined = (
        id: string,
    ): LibrarySummary | undefined =>
        $librarySummaries.find((s: LibrarySummary): boolean => s.id === id);

    const refreshStatuses: () => Promise<void> = async (): Promise<void> => {
        isLoadingStatuses = true;
        globalError = null;
        const res: E.Either<AppError, readonly SyncTargetStatus[]> =
            await getAllSyncStatuses()();
        isLoadingStatuses = false;
        if (E.isRight(res)) {
            statuses = res.right;
        } else {
            globalError = res.left.message;
        }
    };

    const setLibError: (libId: string, msg: string | null) => void = (
        libId: string,
        msg: string | null,
    ): void => {
        const next: Record<string, string> = { ...errorByLib };
        if (msg === null) {
            delete next[libId];
        } else {
            next[libId] = msg;
        }
        errorByLib = next;
    };

    const handlePush: (libId: string) => Promise<void> = async (
        libId: string,
    ): Promise<void> => {
        if (busyLibraryId !== null) {
            return;
        }
        confirmingCompactLibId = null;
        busyLibraryId = libId;
        busyAction = "push";
        setLibError(libId, null);

        const targetArg: O.Option<string> =
            libId === "primary" ? O.none : O.some(libId);
        const res: E.Either<AppError, PushResult> =
            await pushLibrarySync(targetArg)();

        busyLibraryId = null;
        busyAction = null;

        if (E.isRight(res)) {
            lastPushByLib = { ...lastPushByLib, [libId]: res.right };
            clearLibraryDirty(libId);
        } else {
            setLibError(libId, res.left.message);
        }
    };

    const handlePull: (libId: string) => Promise<void> = async (
        libId: string,
    ): Promise<void> => {
        if (busyLibraryId !== null) {
            return;
        }
        confirmingCompactLibId = null;
        busyLibraryId = libId;
        busyAction = "pull";
        setLibError(libId, null);

        const targetArg: O.Option<string> =
            libId === "primary" ? O.none : O.some(libId);
        const res: E.Either<AppError, PullResult> =
            await pullLibrarySync(targetArg)();

        if (E.isRight(res)) {
            lastPullByLib = { ...lastPullByLib, [libId]: res.right };
            clearLibraryDirty(libId);
            const libRes: E.Either<AppError, LibraryStatus> =
                await getLibraryStatus()();
            if (E.isRight(libRes)) {
                applyLibraryStatus(libRes.right);
            }
        } else {
            setLibError(libId, res.left.message);
        }

        busyLibraryId = null;
        busyAction = null;
    };

    const handleCompact: (libId: string) => Promise<void> = async (
        libId: string,
    ): Promise<void> => {
        if (busyLibraryId !== null) {
            return;
        }
        confirmingCompactLibId = null;
        busyLibraryId = libId;
        busyAction = "compact";
        setLibError(libId, null);

        const targetArg: O.Option<string> =
            libId === "primary" ? O.none : O.some(libId);
        const res: E.Either<AppError, CompactResult> =
            await compactLibrarySync(targetArg)();

        busyLibraryId = null;
        busyAction = null;

        if (E.isRight(res)) {
            lastCompactByLib = { ...lastCompactByLib, [libId]: res.right };
        } else {
            setLibError(libId, res.left.message);
        }
    };

    const handleQuickPassword: (
        libId: string,
        remoteUrl: string,
    ) => Promise<void> = async (
        libId: string,
        remoteUrl: string,
    ): Promise<void> => {
        const draft: string = (passwordDraftByLib[libId] ?? "").trim();
        if (!draft || busyLibraryId !== null) {
            return;
        }
        busyLibraryId = libId;
        busyAction = "secret";
        setLibError(libId, null);

        const res: E.Either<AppError, void> = await setSyncPassword(
            remoteUrl,
            draft,
        )();

        busyLibraryId = null;
        busyAction = null;

        if (E.isRight(res)) {
            const nextDrafts: Record<string, string> = {
                ...passwordDraftByLib,
            };
            delete nextDrafts[libId];
            passwordDraftByLib = nextDrafts;
            await refreshStatuses();
        } else {
            setLibError(libId, res.left.message);
        }
    };

    const copyPrUrl: (libId: string, url: string) => Promise<void> = async (
        libId: string,
        url: string,
    ): Promise<void> => {
        await navigator.clipboard.writeText(url);
        copiedPrLibId = libId;
    };

    onMount((): void => {
        void refreshStatuses();
    });
</script>

<svelte:window
    onkeydown={(e: KeyboardEvent): void => {
        if (e.key === "Escape" && busyLibraryId === null) {
            if (confirmingCompactLibId !== null) {
                confirmingCompactLibId = null;
            } else {
                onClose();
            }
        }
    }}
/>

<div
    class="modal-backdrop"
    role="dialog"
    aria-modal="true"
    aria-label="Git vault sync"
>
    <div class="modal-box">
        <header class="modal-header">
            <h2>Git Vault Sync</h2>
            <div class="header-actions">
                <button
                    type="button"
                    class="tui-btn ghost"
                    disabled={isLoadingStatuses || busyLibraryId !== null}
                    onclick={(): void => {
                        void refreshStatuses();
                    }}
                >
                    Refresh
                </button>
                <button
                    type="button"
                    class="tui-btn ghost"
                    disabled={busyLibraryId !== null}
                    onclick={onClose}
                >
                    <span>Close</span>
                    <kbd class="kbd">Esc</kbd>
                </button>
            </div>
        </header>

        {#if globalError}
            <div class="error-banner">Error: {globalError}</div>
        {/if}

        {#if isLoadingStatuses}
            <p class="muted">Inspecting library remotes...</p>
        {:else}
            <div class="sync-list">
                {#each statuses as st (st.library_id)}
                    {@const summary = summaryById(st.library_id)}
                    {@const isDirty = $dirtyLibraries.has(st.library_id)}
                    {@const isBusy = busyLibraryId === st.library_id}
                    {@const isConfirmingCompact =
                        confirmingCompactLibId === st.library_id}
                    {@const pushOut = lastPushByLib[st.library_id]}
                    {@const pullOut = lastPullByLib[st.library_id]}
                    {@const compactOut = lastCompactByLib[st.library_id]}
                    {@const libErr = errorByLib[st.library_id]}
                    <article class="sync-card">
                        <div class="card-top">
                            <div class="card-title">
                                <strong>
                                    {summary ? summary.name : st.library_id}
                                </strong>
                                <span class="badge">[{st.library_id}]</span>
                                {#if isDirty}
                                    <span class="badge dirty">
                                        · unsaved changes
                                    </span>
                                {/if}
                            </div>

                            {#if O.isSome(st.remote_url)}
                                <div class="card-actions">
                                    <button
                                        type="button"
                                        class="tui-btn danger"
                                        disabled={busyLibraryId !== null}
                                        onclick={(): void => {
                                            setLibError(st.library_id, null);
                                            confirmingCompactLibId =
                                                isConfirmingCompact
                                                    ? null
                                                    : st.library_id;
                                        }}
                                    >
                                        {isBusy && busyAction === "compact"
                                            ? "Compacting..."
                                            : "Compact History"}
                                    </button>
                                    <button
                                        type="button"
                                        class="tui-btn"
                                        disabled={busyLibraryId !== null
                                            || (st.encrypted && !st.has_secret)}
                                        onclick={(): void => {
                                            void handlePull(st.library_id);
                                        }}
                                    >
                                        {isBusy && busyAction === "pull"
                                            ? "Pulling..."
                                            : "Pull"}
                                    </button>
                                    <button
                                        type="button"
                                        class="tui-btn accent"
                                        disabled={busyLibraryId !== null
                                            || (st.encrypted && !st.has_secret)}
                                        onclick={(): void => {
                                            void handlePush(st.library_id);
                                        }}
                                    >
                                        {isBusy && busyAction === "push"
                                            ? "Pushing..."
                                            : "Save & Push"}
                                    </button>
                                </div>
                            {/if}
                        </div>

                        <p class="path-line">{st.local_path}</p>

                        {#if O.isSome(st.remote_url)}
                            {@const remoteUrl = st.remote_url.value}
                            <div class="meta-row">
                                {#if O.isSome(st.provider)}
                                    <span class="info-tag">
                                        [{st.provider.value}]
                                    </span>
                                {/if}
                                <span class="remote-url">{remoteUrl}</span>
                            </div>

                            <div class="meta-row">
                                <span class="muted">
                                    {st.encrypted
                                        ? "AES-256-GCM"
                                        : "Unencrypted"}
                                    · secret: {st.secret_source}
                                    {#if st.auto_pull}
                                        · auto-pull: ON
                                    {/if}
                                </span>
                                {#if st.encrypted && !st.has_secret}
                                    <span class="warn-tag">
                                        [password missing]
                                    </span>
                                {/if}
                            </div>

                            {#if isConfirmingCompact}
                                <div class="confirm-box">
                                    <p class="confirm-text">
                                        Rewrite the remote default branch into a
                                        single parentless snapshot commit using
                                        <code>--force-with-lease</code>? Prior
                                        commit history on that branch will be
                                        dropped.
                                    </p>
                                    <div class="confirm-actions">
                                        <button
                                            type="button"
                                            class="tui-btn"
                                            disabled={busyLibraryId !== null}
                                            onclick={(): void => {
                                                confirmingCompactLibId = null;
                                            }}
                                        >
                                            Cancel
                                        </button>
                                        <button
                                            type="button"
                                            class="tui-btn danger"
                                            disabled={busyLibraryId !== null}
                                            onclick={(): void => {
                                                void handleCompact(
                                                    st.library_id,
                                                );
                                            }}
                                        >
                                            Confirm Compact
                                        </button>
                                    </div>
                                </div>
                            {/if}

                            {#if st.encrypted && !st.has_secret && st.secret_source === "os-keyring"}
                                <div class="secret-row">
                                    <input
                                        class="tui-input grow-input"
                                        type="password"
                                        placeholder="Set vault password in OS keyring..."
                                        value={passwordDraftByLib[st.library_id]
                                            ?? ""}
                                        oninput={(e: Event): void => {
                                            const val: string = (
                                                e.currentTarget as HTMLInputElement
                                            ).value;
                                            passwordDraftByLib = {
                                                ...passwordDraftByLib,
                                                [st.library_id]: val,
                                            };
                                        }}
                                    />
                                    <button
                                        type="button"
                                        class="tui-btn accent"
                                        disabled={busyLibraryId !== null}
                                        onclick={(): void => {
                                            void handleQuickPassword(
                                                st.library_id,
                                                remoteUrl,
                                            );
                                        }}
                                    >
                                        Save Key
                                    </button>
                                </div>
                            {/if}
                        {:else}
                            <p class="muted">
                                Local only — configure a Git remote in Settings
                                or Nix to enable vault sync.
                            </p>
                        {/if}

                        {#if libErr}
                            <div class="error-banner">{libErr}</div>
                        {/if}

                        {#if pushOut}
                            <div class="result-box">
                                <div>
                                    Pushed <strong>{pushOut.branch}</strong>
                                    ({pushOut.chunk_count} chunk{pushOut.chunk_count
                                    === 1
                                        ? ""
                                        : "s"},
                                    {formatBytes(pushOut.total_bytes)})
                                </div>
                                {#if O.isSome(pushOut.pr_url)}
                                    {@const prUrl = pushOut.pr_url.value}
                                    <div class="pr-row">
                                        <code class="pr-url">{prUrl}</code>
                                        <button
                                            type="button"
                                            class="tui-btn accent"
                                            onclick={(): void => {
                                                void copyPrUrl(
                                                    st.library_id,
                                                    prUrl,
                                                );
                                            }}
                                        >
                                            {copiedPrLibId === st.library_id
                                                ? "Copied!"
                                                : "Copy PR URL"}
                                        </button>
                                    </div>
                                {:else}
                                    <div class="muted">
                                        No changes since last commit ({pushOut.commit_sha.slice(
                                            0,
                                            8,
                                        )}).
                                    </div>
                                {/if}
                            </div>
                        {/if}

                        {#if pullOut}
                            <div class="result-box">
                                Pulled commit
                                <code>{pullOut.commit_sha.slice(0, 8)}</code>
                                ({pullOut.chunk_count} chunk{pullOut.chunk_count
                                === 1
                                    ? ""
                                    : "s"},
                                {formatBytes(pullOut.total_bytes)})
                            </div>
                        {/if}

                        {#if compactOut}
                            <div class="result-box">
                                Compacted
                                <strong>{compactOut.default_branch}</strong>
                                (<code>
                                    {compactOut.previous_sha.slice(0, 8)}
                                </code>
                                →
                                <code>
                                    {compactOut.commit_sha.slice(0, 8)}
                                </code>)
                            </div>
                        {/if}
                    </article>
                {/each}
            </div>
        {/if}
    </div>
</div>

<style>
    .modal-backdrop {
        position: fixed;
        inset: 0;
        background: rgba(0, 0, 0, 0.72);
        display: flex;
        align-items: center;
        justify-content: center;
        z-index: 55;
        padding: 1rem;
    }
    .modal-box {
        width: min(740px, 100%);
        max-height: 88vh;
        overflow-y: auto;
        background: var(--bg);
        border: 1px solid var(--border-strong, var(--border));
        border-radius: 4px;
        padding: 1.25rem;
        display: flex;
        flex-direction: column;
        gap: 0.9rem;
        box-shadow: 0 12px 32px rgba(0, 0, 0, 0.5);
    }
    .modal-header {
        display: flex;
        justify-content: space-between;
        align-items: center;
        padding-bottom: 0.65rem;
        border-bottom: 1px solid var(--border);
    }
    .header-actions,
    .card-actions,
    .card-title,
    .meta-row,
    .secret-row,
    .pr-row,
    .confirm-actions {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.5rem;
    }
    h2 {
        margin: 0;
        font-size: 1rem;
        color: var(--accent);
    }
    .sync-list {
        display: flex;
        flex-direction: column;
        gap: 0.75rem;
    }
    .sync-card {
        border: 1px solid var(--border);
        border-radius: 3px;
        background: var(--bg-alt);
        padding: 0.85rem;
        display: flex;
        flex-direction: column;
        gap: 0.45rem;
    }
    .card-top {
        display: flex;
        flex-wrap: wrap;
        justify-content: space-between;
        align-items: center;
        gap: 0.5rem;
    }
    .badge {
        color: var(--fg-muted);
        font-size: 0.8rem;
    }
    .badge.dirty {
        color: var(--accent);
    }
    .info-tag {
        color: var(--info);
        font-size: 0.82rem;
    }
    .warn-tag {
        color: var(--danger);
        font-size: 0.82rem;
    }
    .path-line,
    .muted {
        margin: 0;
        color: var(--fg-muted);
        font-size: 0.82rem;
        word-break: break-all;
    }
    .remote-url {
        color: var(--fg);
        font-size: 0.84rem;
        word-break: break-all;
    }
    .grow-input {
        flex: 1;
        min-width: 12rem;
    }
    .confirm-box {
        background: color-mix(in srgb, var(--danger) 10%, var(--bg));
        border: 1px solid color-mix(in srgb, var(--danger) 50%, var(--border));
        border-radius: 3px;
        padding: 0.65rem 0.75rem;
        display: flex;
        flex-direction: column;
        gap: 0.55rem;
    }
    .confirm-text {
        margin: 0;
        font-size: 0.82rem;
        color: var(--fg);
    }
    .confirm-actions {
        justify-content: flex-end;
    }
    .result-box {
        background: var(--bg);
        border: 1px solid var(--border);
        border-radius: 3px;
        padding: 0.55rem 0.7rem;
        font-size: 0.82rem;
        display: flex;
        flex-direction: column;
        gap: 0.45rem;
    }
    .pr-url {
        flex: 1;
        color: var(--accent-2);
        word-break: break-all;
    }
    .error-banner {
        background: color-mix(in srgb, var(--danger) 14%, var(--bg-alt));
        border: 1px solid color-mix(in srgb, var(--danger) 55%, var(--border));
        border-radius: 3px;
        color: var(--danger);
        padding: 0.45rem 0.75rem;
        font-size: 0.84rem;
    }
</style>
