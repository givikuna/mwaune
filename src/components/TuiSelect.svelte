<script lang="ts">
    export interface SelectOption {
        readonly value: string;
        readonly label: string;
    }

    interface Props {
        readonly value:     string;
        readonly options:   readonly SelectOption[];
        readonly ariaLabel: string;
        readonly onChange:  (next: string) => void;
        readonly disabled?: boolean;
        readonly openUp?:   boolean;
    }

    let {
        value,
        options,
        ariaLabel,
        onChange,
        disabled = false,
        openUp = false,
    }: Props = $props();

    const listboxId: string = `tui-listbox-${crypto.randomUUID()}`;

    let isOpen: boolean = $state<boolean>(false);
    let highlightedIndex: number = $state<number>(0);
    let rootRef: HTMLDivElement | null = $state<HTMLDivElement | null>(null);
    let triggerRef: HTMLButtonElement | null = $state<HTMLButtonElement | null>(
        null,
    );

    const selectedLabel: string = $derived(
        options.find((o: SelectOption): boolean => o.value === value)?.label
            ?? value,
    );

    const openMenu: () => void = (): void => {
        if (disabled) {
            return;
        }
        const idx: number = options.findIndex(
            (o: SelectOption): boolean => o.value === value,
        );
        highlightedIndex = idx >= 0 ? idx : 0;
        isOpen = true;
    };

    const closeMenu: () => void = (): void => {
        isOpen = false;
    };

    const toggleMenu: () => void = (): void => {
        if (isOpen) {
            closeMenu();
        } else {
            openMenu();
        }
    };

    const commitOption: (next: string) => void = (next: string): void => {
        onChange(next);
        isOpen = false;
        triggerRef?.focus();
    };

    const moveHighlight: (delta: number) => void = (delta: number): void => {
        if (options.length === 0) {
            return;
        }
        highlightedIndex =
            (highlightedIndex + delta + options.length) % options.length;
    };

    const handleKeydown: (e: KeyboardEvent) => void = (
        e: KeyboardEvent,
    ): void => {
        if (disabled) {
            return;
        }

        if (!isOpen) {
            if (
                e.key === "Enter"
                || e.key === " "
                || e.key === "ArrowDown"
                || e.key === "ArrowUp"
            ) {
                e.preventDefault();
                e.stopPropagation();
                openMenu();
            }
            return;
        }

        if (e.key === "ArrowDown" || e.key === "j") {
            e.preventDefault();
            e.stopPropagation();
            moveHighlight(1);
        } else if (e.key === "ArrowUp" || e.key === "k") {
            e.preventDefault();
            e.stopPropagation();
            moveHighlight(-1);
        } else if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            e.stopPropagation();
            const chosen: SelectOption | undefined = options[highlightedIndex];
            if (chosen) {
                commitOption(chosen.value);
            }
        } else if (e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            closeMenu();
            triggerRef?.focus();
        } else if (e.key === "Tab") {
            closeMenu();
        }
    };

    const handleWindowClick: (e: MouseEvent) => void = (
        e: MouseEvent,
    ): void => {
        if (!isOpen) {
            return;
        }
        const target: Node | null = e.target as Node | null;
        if (rootRef && target && !rootRef.contains(target)) {
            closeMenu();
        }
    };
</script>

<svelte:window onclick={handleWindowClick} />

<div
    bind:this={rootRef}
    class="tui-select"
>
    <button
        bind:this={triggerRef}
        type="button"
        class="tui-input select-trigger"
        class:open={isOpen}
        {disabled}
        role="combobox"
        aria-expanded={isOpen}
        aria-haspopup="listbox"
        aria-controls={listboxId}
        aria-label={ariaLabel}
        onclick={toggleMenu}
        onkeydown={handleKeydown}
    >
        <span class="trigger-label">{selectedLabel}</span>
        <svg
            class="chevron"
            class:flipped={isOpen}
            width="10"
            height="6"
            viewBox="0 0 10 6"
            aria-hidden="true"
        >
            <path
                d="M1 1l4 4 4-4"
                fill="none"
                stroke="currentColor"
                stroke-width="1.5"
                stroke-linecap="round"
                stroke-linejoin="round"
            />
        </svg>
    </button>

    {#if isOpen}
        <ul
            id={listboxId}
            class="select-menu"
            class:open-up={openUp}
            role="listbox"
            aria-label={ariaLabel}
        >
            {#each options as opt, i (opt.value)}
                <li role="presentation">
                    <button
                        type="button"
                        role="option"
                        aria-selected={opt.value === value}
                        class="select-option"
                        class:selected={opt.value === value}
                        class:highlighted={i === highlightedIndex}
                        onmouseenter={(): void => {
                            highlightedIndex = i;
                        }}
                        onclick={(): void => commitOption(opt.value)}
                    >
                        <span class="opt-label">{opt.label}</span>
                        {#if opt.value === value}
                            <span
                                class="opt-mark"
                                aria-hidden="true"
                            >
                                •
                            </span>
                        {/if}
                    </button>
                </li>
            {/each}
        </ul>
    {/if}
</div>

<style>
    .tui-select {
        position: relative;
        display: inline-block;
    }
    .select-trigger {
        width: 100%;
        display: inline-flex;
        align-items: center;
        justify-content: space-between;
        gap: 0.65rem;
        cursor: pointer;
        text-align: left;
    }
    .select-trigger.open {
        border-color: var(--accent);
    }
    .select-trigger:disabled {
        opacity: 0.45;
        cursor: not-allowed;
    }
    .trigger-label {
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
    }
    .chevron {
        flex-shrink: 0;
        color: var(--fg-muted);
        transition: transform 120ms ease;
    }
    .chevron.flipped {
        transform: rotate(180deg);
        color: var(--accent);
    }
    .select-menu {
        position: absolute;
        top: calc(100% + 4px);
        left: 0;
        min-width: 100%;
        width: max-content;
        max-width: 18rem;
        max-height: 14rem;
        overflow-y: auto;
        margin: 0;
        padding: 0.25rem;
        list-style: none;
        background: var(--bg-alt);
        border: 1px solid var(--border-strong, var(--border));
        border-radius: 3px;
        box-shadow: 0 8px 24px rgba(0, 0, 0, 0.45);
        z-index: 60;
    }
    .select-menu.open-up {
        top: auto;
        bottom: calc(100% + 4px);
    }
    .select-option {
        width: 100%;
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 0.75rem;
        background: transparent;
        border: none;
        border-radius: 2px;
        color: var(--fg);
        font-family: inherit;
        font-size: 0.84rem;
        padding: 0.34rem 0.55rem;
        text-align: left;
        cursor: pointer;
    }
    .select-option.highlighted {
        background: var(--bg-elev);
    }
    .select-option.selected {
        color: var(--accent);
    }
    .opt-label {
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
    }
    .opt-mark {
        color: var(--accent);
        flex-shrink: 0;
    }
</style>
