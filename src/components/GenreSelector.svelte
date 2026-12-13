<script lang="ts">
    import TuiSelect, { type SelectOption } from "./TuiSelect.svelte";

    interface Props {
        readonly selectedGenres:  readonly string[];
        readonly availableGenres: readonly string[];
        readonly onChange:        (next: readonly string[]) => void;
    }

    let { selectedGenres, availableGenres, onChange }: Props = $props();

    let newGenreDraft: string = $state<string>("");

    const selectedLower: ReadonlySet<string> = $derived(
        new Set<string>(
            selectedGenres.map((g: string): string => g.toLowerCase()),
        ),
    );

    const remainingGenres: readonly string[] = $derived(
        availableGenres.filter(
            (g: string): boolean => !selectedLower.has(g.toLowerCase()),
        ),
    );

    const dropdownOptions: readonly SelectOption[] = $derived([
        {
            value: "",
            label:
                remainingGenres.length > 0
                    ? "Pick a genre..."
                    : availableGenres.length > 0
                      ? "All saved genres selected"
                      : "No saved genres yet",
        },
        ...remainingGenres.map((g: string): SelectOption => ({
            value: g,
            label: g,
        })),
    ]);

    const addGenre: (raw: string) => void = (raw: string): void => {
        const clean: string = raw.trim();
        if (!clean || selectedLower.has(clean.toLowerCase())) {
            return;
        }
        onChange([...selectedGenres, clean]);
    };

    const removeGenre: (genre: string) => void = (genre: string): void => {
        onChange(selectedGenres.filter((g: string): boolean => g !== genre));
    };

    const commitDraft: () => void = (): void => {
        addGenre(newGenreDraft);
        newGenreDraft = "";
    };
</script>

<div class="genre-selector">
    <div
        class="chosen-box"
        aria-label="Chosen genres"
    >
        {#if selectedGenres.length === 0}
            <span class="empty-hint">No genres selected</span>
        {:else}
            {#each selectedGenres as genre (genre)}
                <span class="chosen-tag">
                    <span>{genre}</span>
                    <button
                        type="button"
                        class="tag-remove"
                        aria-label={`Remove genre ${genre}`}
                        onclick={(): void => removeGenre(genre)}
                    >
                        ×
                    </button>
                </span>
            {/each}
        {/if}
    </div>

    <div class="picker-row">
        <div class="dropdown-wrap">
            <TuiSelect
                ariaLabel="Choose a genre"
                value=""
                options={dropdownOptions}
                disabled={remainingGenres.length === 0}
                onChange={(picked: string): void => {
                    if (picked) {
                        addGenre(picked);
                    }
                }}
            />
        </div>

        <input
            class="tui-input custom-input"
            placeholder="Or type a new genre..."
            bind:value={newGenreDraft}
            onkeydown={(e: KeyboardEvent): void => {
                if (e.key === "Enter") {
                    e.preventDefault();
                    commitDraft();
                }
            }}
        />
        <button
            type="button"
            class="tui-btn"
            onclick={commitDraft}
        >
            Add
        </button>
    </div>
</div>

<style>
    .genre-selector {
        display: flex;
        flex-direction: column;
        gap: 0.45rem;
    }
    .chosen-box {
        min-height: 2.2rem;
        padding: 0.35rem 0.5rem;
        background: var(--bg-alt);
        border: 1px solid var(--border);
        border-radius: 3px;
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.35rem;
    }
    .empty-hint {
        color: var(--fg-muted);
        font-size: 0.82rem;
        font-style: italic;
    }
    .chosen-tag {
        display: inline-flex;
        align-items: center;
        gap: 0.35rem;
        padding: 0.16rem 0.45rem;
        border: 1px solid var(--accent);
        border-radius: 3px;
        background: color-mix(in srgb, var(--accent) 12%, var(--bg-elev));
        color: var(--accent);
        font-size: 0.82rem;
    }
    .tag-remove {
        background: none;
        border: none;
        color: inherit;
        font-family: inherit;
        font-size: 0.95rem;
        line-height: 1;
        padding: 0 0.1rem;
        cursor: pointer;
        opacity: 0.75;
    }
    .tag-remove:hover {
        opacity: 1;
        color: var(--danger);
    }
    .picker-row {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.5rem;
    }
    .dropdown-wrap {
        min-width: 12.5rem;
    }
    .custom-input {
        flex: 1;
        min-width: 10rem;
    }
</style>
