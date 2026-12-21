<script lang="ts">
import { links, useRouter } from "@dvcol/svelte-simple-router/router";
import type { Snippet } from "svelte";
import Sidebar from "./Sidebar.svelte";
import { catalogModel, selectDocument } from "./catalog/effects";

const CLOSED_TABS_KEY = "gulfi_closed_tabs";

function loadClosedTabs(): string[] {
	try {
		const raw = localStorage.getItem(CLOSED_TABS_KEY);
		if (!raw) return [];
		const parsed: unknown = JSON.parse(raw);
		return Array.isArray(parsed)
			? parsed.filter((item): item is string => typeof item === "string")
			: [];
	} catch {
		return [];
	}
}

function persistClosedTabs(tabs: string[]) {
	try {
		localStorage.setItem(CLOSED_TABS_KEY, JSON.stringify(tabs));
	} catch {
		// Ignore storage quota / privacy mode errors
	}
}

let { children }: { children?: Snippet } = $props();

const router = useRouter();
let sidebarExpanded = $state(false);
let closedTabs = $state<string[]>(loadClosedTabs());
let closedMenuOpen = $state(false);

const currentPath = $derived(router.route?.path ?? window.location.pathname);
const openDocs = $derived(
	$catalogModel.documents.filter((doc) => !closedTabs.includes(doc.name)),
);
const closedDocs = $derived(
	$catalogModel.documents.filter((doc) => closedTabs.includes(doc.name)),
);

$effect(() => {
	const activeName = $catalogModel.activeName;
	if (activeName && closedTabs.includes(activeName)) {
		closedTabs = closedTabs.filter((name) => name !== activeName);
		persistClosedTabs(closedTabs);
	}
});

$effect(() => {
	if (closedDocs.length === 0 && closedMenuOpen) {
		closedMenuOpen = false;
	}
});

function isDatasetTabActive(name: string): boolean {
	return currentPath === "/" && $catalogModel.activeName === name;
}

function closeTab(name: string) {
	const idx = openDocs.findIndex((doc) => doc.name === name);
	const remaining = openDocs.filter((doc) => doc.name !== name);
	if (!closedTabs.includes(name)) {
		closedTabs = [...closedTabs, name];
		persistClosedTabs(closedTabs);
	}
	if ($catalogModel.activeName === name) {
		const nextDoc = remaining[idx] ?? remaining[idx - 1] ?? null;
		selectDocument(nextDoc?.name ?? null);
	}
}

function reopenTab(name: string) {
	closedTabs = closedTabs.filter((item) => item !== name);
	persistClosedTabs(closedTabs);
	selectDocument(name);
	closedMenuOpen = false;
}

function reopenAllTabs() {
	closedTabs = [];
	persistClosedTabs(closedTabs);
	if (!$catalogModel.activeName && $catalogModel.documents.length > 0) {
		selectDocument($catalogModel.documents[0].name);
	}
	closedMenuOpen = false;
}
</script>

<svelte:window
	onkeydown={(e) => {
		if (e.key === "Escape" && closedMenuOpen) {
			closedMenuOpen = false;
		}
	}}
	onclick={(e) => {
		if (!closedMenuOpen) return;
		const target = e.target as HTMLElement | null;
		if (!target?.closest(".closed-tabs-menu")) {
			closedMenuOpen = false;
		}
	}}
/>

<div class="app-shell" use:links>
<header class="tab-chrome">
	<div class="chrome-left">
		<a
			href="/"
			class="brand-mark"
			title="gulfi"
		>
			<span class="brand-glyph">g</span>
			<span class="brand-name">gulfi</span>
		</a>
		<button
			type="button"
			class="chrome-icon-btn"
			aria-label={sidebarExpanded ? "Contraer barra lateral" : "Expandir barra lateral"}
			title={sidebarExpanded ? "Contraer barra lateral" : "Expandir barra lateral"}
			aria-pressed={sidebarExpanded}
			onclick={() => (sidebarExpanded = !sidebarExpanded)}
		>
			<svg
				xmlns="http://www.w3.org/2000/svg"
				width="18"
				height="18"
				viewBox="0 0 24 24"
				fill="none"
				stroke="currentColor"
				stroke-width="2"
				stroke-linecap="round"
				stroke-linejoin="round"
			>
				<rect width="18" height="18" x="3" y="3" rx="2" />
				<path d="M9 3v18" />
			</svg>
		</button>
	</div>

	<div class="dataset-tabs" role="tablist" aria-label="Datasets">
		{#each openDocs as doc (doc.name)}
			{@const active = isDatasetTabActive(doc.name)}
			<div class="dataset-tab" class:active>
				<a
					href="/"
					role="tab"
					aria-selected={active}
					class="tab-link"
					title={`${doc.name} (${doc.row_count} ${doc.row_count === 1 ? "fila" : "filas"})`}
					onclick={() => selectDocument(doc.name)}
				>
					{#if active}
						<span class="tab-dot" aria-hidden="true"></span>
					{/if}
					<span class="tab-label">{doc.name}</span>
				</a>
				<button
					type="button"
					class="tab-close-btn"
					title={`Cerrar pestaña ${doc.name}`}
					aria-label={`Cerrar pestaña ${doc.name}`}
					onclick={() => closeTab(doc.name)}
				>
					&times;
				</button>
			</div>
		{/each}

		<a
			href="/ingest"
			class="tab-add-btn"
			class:active={currentPath === "/ingest"}
			title="Cargar nuevo dataset"
			aria-label="Cargar nuevo dataset"
		>
			<svg
				xmlns="http://www.w3.org/2000/svg"
				width="17"
				height="17"
				viewBox="0 0 24 24"
				fill="none"
				stroke="currentColor"
				stroke-width="2"
				stroke-linecap="round"
				stroke-linejoin="round"
			>
				<path d="M5 12h14" />
				<path d="M12 5v14" />
			</svg>
		</a>
	</div>

	{#if closedDocs.length > 0}
		<div class="closed-tabs-menu">
			<button
				type="button"
				class="closed-tabs-trigger"
				aria-expanded={closedMenuOpen}
				aria-haspopup="menu"
				title="Reabrir pestañas cerradas"
				onclick={() => (closedMenuOpen = !closedMenuOpen)}
			>
				<span>Cerradas ({closedDocs.length})</span>
				<svg
					xmlns="http://www.w3.org/2000/svg"
					width="14"
					height="14"
					viewBox="0 0 24 24"
					fill="none"
					stroke="currentColor"
					stroke-width="2"
					stroke-linecap="round"
					stroke-linejoin="round"
				>
					<path d="m6 9 6 6 6-6" />
				</svg>
			</button>

			{#if closedMenuOpen}
				<div class="closed-tabs-popover" role="menu">
					{#each closedDocs as doc (doc.name)}
						<a
							href="/"
							role="menuitem"
							class="closed-tab-item"
							onclick={() => reopenTab(doc.name)}
						>
							<span class="closed-tab-name">{doc.name}</span>
							<span class="closed-tab-meta">
								{doc.row_count.toLocaleString("es-AR")}
							</span>
						</a>
					{/each}
					{#if closedDocs.length > 1}
						<div class="closed-tabs-divider"></div>
						<button
							type="button"
							role="menuitem"
							class="closed-tab-item reopen-all"
							onclick={reopenAllTabs}
						>
							Reabrir todas
						</button>
					{/if}
				</div>
			{/if}
		</div>
	{/if}
</header>

<div class="content-wrapper">
	<Sidebar
		expanded={sidebarExpanded}
		{currentPath}
	/>
	<div class="workspace-frame">
		{@render children?.()}
	</div>
</div>
</div>

<style>
.app-shell {
	display: flex;
	flex-direction: column;
	height: 100vh;
	width: 100%;
	overflow: hidden;
}

.tab-chrome {
	display: flex;
	align-items: flex-end;
	gap: 0.6rem;
	height: 48px;
	padding: 0 0.85rem 0 0;
	background: var(--surface-chrome);
	border-bottom: 1px solid var(--border-subtle);
	flex-shrink: 0;
	user-select: none;
}

.chrome-left {
	display: flex;
	align-items: center;
	gap: 0.45rem;
	height: 100%;
	padding: 0 0.55rem 0 0.75rem;
	flex-shrink: 0;
}

.brand-mark {
	display: inline-flex;
	align-items: center;
	gap: 0.5rem;
	text-decoration: none;
	color: var(--text-primary);
	padding: 0.25rem 0.35rem;
	border-radius: 6px;
}

.brand-glyph {
	display: inline-flex;
	align-items: center;
	justify-content: center;
	width: 28px;
	height: 28px;
	border-radius: 7px;
	background: #181c20;
	color: #ffffff;
	font-weight: 800;
	font-size: 0.98rem;
	letter-spacing: -0.02em;
}

.brand-name {
	font-weight: 700;
	font-size: 1rem;
	letter-spacing: 0.01em;
	color: var(--text-primary);
}

.chrome-icon-btn {
	display: inline-flex;
	align-items: center;
	justify-content: center;
	width: 32px;
	height: 32px;
	border: none;
	border-radius: 6px;
	background: transparent;
	color: var(--text-muted);
	cursor: pointer;
	transition: background-color 120ms ease, color 120ms ease;
}

.chrome-icon-btn:hover {
	background: rgba(17, 24, 39, 0.06);
	color: var(--text-primary);
}

.dataset-tabs {
	display: flex;
	align-items: flex-end;
	gap: 3px;
	flex: 1;
	min-width: 0;
	height: 100%;
	overflow-x: auto;
	scrollbar-width: none;
}

.dataset-tabs::-webkit-scrollbar {
	display: none;
}

.dataset-tab {
	display: inline-flex;
	align-items: center;
	height: 39px;
	max-width: 17rem;
	border-radius: 8px 8px 0 0;
	border: 1px solid transparent;
	border-bottom: none;
	color: var(--text-muted);
	background: transparent;
	white-space: nowrap;
	position: relative;
	transition: background-color 120ms ease, color 120ms ease;
}

.dataset-tab:hover {
	color: var(--text-primary);
	background: rgba(255, 255, 255, 0.55);
}

.dataset-tab.active {
	background: var(--surface-canvas);
	color: var(--text-primary);
	border-color: var(--border-subtle);
	margin-bottom: -1px;
	height: 40px;
	z-index: 2;
}

.tab-link {
	display: inline-flex;
	align-items: center;
	gap: 0.45rem;
	height: 100%;
	min-width: 0;
	padding: 0 0.35rem 0 0.9rem;
	text-decoration: none;
	font-size: 0.92rem;
	font-weight: 500;
	color: inherit;
}

.dataset-tab.active .tab-link {
	font-weight: 600;
}

.tab-dot {
	width: 7px;
	height: 7px;
	border-radius: 999px;
	background: var(--my-green);
	flex-shrink: 0;
}

.tab-label {
	overflow: hidden;
	text-overflow: ellipsis;
}

.tab-close-btn {
	display: inline-flex;
	align-items: center;
	justify-content: center;
	width: 22px;
	height: 22px;
	margin-right: 0.4rem;
	border: none;
	border-radius: 5px;
	background: transparent;
	color: var(--text-muted);
	font-size: 1.05rem;
	line-height: 1;
	cursor: pointer;
	opacity: 0;
	flex-shrink: 0;
	transition: opacity 120ms ease, background-color 120ms ease, color 120ms ease;
}

.dataset-tab.active .tab-close-btn,
.dataset-tab:hover .tab-close-btn,
.tab-close-btn:focus-visible {
	opacity: 1;
}

.tab-close-btn:hover {
	background: rgba(17, 24, 39, 0.08);
	color: var(--text-primary);
}

.tab-add-btn {
	display: inline-flex;
	align-items: center;
	justify-content: center;
	width: 32px;
	height: 32px;
	margin: 0 0 5px 4px;
	border-radius: 6px;
	color: var(--text-muted);
	text-decoration: none;
	flex-shrink: 0;
	transition: background-color 120ms ease, color 120ms ease;
}

.tab-add-btn:hover,
.tab-add-btn.active {
	background: rgba(17, 24, 39, 0.07);
	color: var(--text-primary);
}

.closed-tabs-menu {
	position: relative;
	display: flex;
	align-items: center;
	height: 100%;
	flex-shrink: 0;
}

.closed-tabs-trigger {
	display: inline-flex;
	align-items: center;
	gap: 0.35rem;
	height: 32px;
	padding: 0 0.65rem;
	border: 1px solid var(--border-subtle);
	border-radius: 7px;
	background: var(--surface-canvas);
	color: var(--text-secondary);
	font-size: 0.84rem;
	font-weight: 500;
	cursor: pointer;
	transition: background-color 120ms ease, border-color 120ms ease;
}

.closed-tabs-trigger:hover {
	background: var(--surface-hover);
	border-color: var(--border-strong);
	color: var(--text-primary);
}

.closed-tabs-popover {
	position: absolute;
	top: calc(100% + 4px);
	right: 0;
	min-width: 14rem;
	max-height: 20rem;
	overflow-y: auto;
	padding: 0.35rem;
	background: var(--surface-canvas);
	border: 1px solid var(--border-subtle);
	border-radius: 8px;
	box-shadow: 0 8px 24px rgba(16, 24, 40, 0.12);
	z-index: 50;
	display: flex;
	flex-direction: column;
	gap: 2px;
}

.closed-tab-item {
	display: flex;
	align-items: center;
	justify-content: space-between;
	gap: 0.75rem;
	width: 100%;
	padding: 0.45rem 0.65rem;
	border: none;
	border-radius: 6px;
	background: transparent;
	color: var(--text-primary);
	text-decoration: none;
	font-size: 0.88rem;
	font-weight: 500;
	text-align: left;
	cursor: pointer;
}

.closed-tab-item:hover {
	background: var(--surface-hover);
}

.closed-tab-name {
	overflow: hidden;
	text-overflow: ellipsis;
	white-space: nowrap;
}

.closed-tab-meta {
	font-size: 0.78rem;
	color: var(--text-muted);
	font-variant-numeric: tabular-nums;
	flex-shrink: 0;
}

.closed-tabs-divider {
	height: 1px;
	background: var(--border-hairline);
	margin: 0.25rem 0;
}

.reopen-all {
	color: var(--my-dark-green);
	font-weight: 600;
}

.workspace-frame {
	flex: 1;
	min-width: 0;
	min-height: 0;
	display: flex;
	flex-direction: column;
	background: var(--surface-canvas);
	overflow: hidden;
}
</style>
