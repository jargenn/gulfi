<script lang="ts">
import { onDestroy } from "svelte";
import HistoryFloating from "../lib/HistoryFloating.svelte";
import RowDrawer from "../lib/RowDrawer.svelte";
import Table from "../lib/Table.svelte";
import {
	activeDocumentStore,
	catalogModel,
	selectDocument,
} from "../lib/catalog/effects";
import { formatBytes, indexModeLabel } from "../lib/catalog/state";
import { createSearchRuntime } from "../lib/search/effects";
import {
	buildExportSelection,
	PAGE_SIZE_OPTIONS,
	pageRows,
	totalPages,
} from "../lib/search/state";
import type { SearchStrategy } from "../lib/api/types";

const { model, dispatch, destroy } = createSearchRuntime();
onDestroy(destroy);

const showHybridControls = $derived(
	$model.strategy === "ReciprocalRankFusion",
);
const visibleRows = $derived(pageRows($model));
const pageCount = $derived(totalPages($model));
const exportSelection = $derived(buildExportSelection($model));
const downloadDisabled = $derived(exportSelection.totalRowCount === 0);
const exportBadge = $derived.by(() => {
	if (downloadDisabled) return "";
	const colPart = `${exportSelection.columnCount}c`;
	const searchPart =
		exportSelection.searchCount > 1
			? ` · ${exportSelection.searchCount}b`
			: "";
	return `${exportSelection.totalRowCount}f · ${colPart}${searchPart} · ${exportSelection.weightLabel}`;
});
const inspectedRow = $derived(
	$model.inspectedRowIndex !== null
		? ($model.rows[$model.inspectedRowIndex] ?? null)
		: null,
);

function handleSubmit(event: SubmitEvent) {
	event.preventDefault();
	dispatch({ type: "SEARCH_SUBMITTED" });
}
</script>

<main class="search-workspace">
	{#if !$catalogModel.isLoading && $catalogModel.documents.length === 0}
		<div class="onboarding-wrap">
			<section class="onboarding-card">
				<h1>Todavía no hay datasets cargados</h1>
				<p>
					Cargá un archivo CSV, TSV, JSON o JSONL para indexarlo y empezar a buscar.
				</p>
				<a href="/ingest" class="btn search-button onboarding-cta">
					Cargar primer dataset
				</a>
			</section>
		</div>
	{:else if !$catalogModel.isLoading && !$activeDocumentStore}
		<div class="onboarding-wrap">
			<section class="onboarding-card">
				<h1>Todas las pestañas están cerradas</h1>
				<p>
					Elegí un dataset para volver a abrirlo o cargá uno nuevo.
				</p>
				<div class="reopen-list">
					{#each $catalogModel.documents as doc (doc.name)}
						<button
							type="button"
							class="btn btn-outline btn-sm"
							onclick={() => selectDocument(doc.name)}
						>
							{doc.name}
						</button>
					{/each}
				</div>
			</section>
		</div>
	{:else}
		<HistoryFloating
			onSelectQuery={(query) =>
				dispatch({ type: "SELECT_HISTORY_QUERY", query })}
		/>

		<header class="workspace-header">
			<div class="header-left">
				{#if $activeDocumentStore}
					<h1 class="dataset-title">{$activeDocumentStore.name}</h1>
					<div class="dataset-meta">
						<span>
							{$activeDocumentStore.row_count.toLocaleString("es-AR")}
							{$activeDocumentStore.row_count === 1 ? "fila" : "filas"}
						</span>
						<span class="meta-dot" aria-hidden="true">&middot;</span>
						<span>{formatBytes($activeDocumentStore.size_bytes)}</span>
						<span class="meta-dot" aria-hidden="true">&middot;</span>
						<span
							class="mode-pill"
							class:hybrid={$activeDocumentStore.vec_count > 0}
						>
							{indexModeLabel($activeDocumentStore)}
						</span>
						{#if $activeDocumentStore.vec_count > 0}
							<span
								class="model-pill"
								title="Modelo de embeddings usado en este dataset"
							>
								{$activeDocumentStore.embedding_model}
							</span>
						{/if}
					</div>
				{/if}
			</div>

			<div class="header-actions">
				{#if $model.favoriteSaved}
					<span class="saved-badge">Guardado en favoritos</span>
				{/if}

				<button
					type="button"
					class="btn btn-outline btn-sm"
					disabled={downloadDisabled}
					title={downloadDisabled
						? "Seleccioná filas o columnas para exportar"
						: `Descargar CSV (${exportBadge})`}
					onclick={() => dispatch({ type: "DOWNLOAD_CSV_REQUESTED" })}
				>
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
						<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
						<polyline points="7 10 12 15 17 10" />
						<line x1="12" x2="12" y1="15" y2="3" />
					</svg>
					<span>Exportar CSV</span>
					{#if exportBadge}
						<span class="export-meta">{exportBadge}</span>
					{/if}
				</button>

				<button
					type="button"
					class="btn btn-icon"
					aria-label="Guardar como favorito"
					title="Guardar como favorito"
					disabled={downloadDisabled}
					onclick={() => dispatch({ type: "SAVE_FAVORITE_REQUESTED" })}
				>
					<svg
						xmlns="http://www.w3.org/2000/svg"
						width="15"
						height="15"
						viewBox="0 0 24 24"
						fill="none"
						stroke="currentColor"
						stroke-width="2"
						stroke-linecap="round"
						stroke-linejoin="round"
					>
						<path
							d="M11.525 2.295a.53.53 0 0 1 .95 0l2.31 4.679a2.123 2.123 0 0 0 1.595 1.16l5.166.756a.53.53 0 0 1 .294.904l-3.736 3.638a2.123 2.123 0 0 0-.611 1.878l.882 5.14a.53.53 0 0 1-.771.56l-4.618-2.428a2.122 2.122 0 0 0-1.973 0L6.396 21.01a.53.53 0 0 1-.77-.56l.881-5.139a2.122 2.122 0 0 0-.611-1.879L2.16 9.795a.53.53 0 0 1 .294-.906l5.165-.755a2.122 2.122 0 0 0 1.597-1.16z"
						/>
					</svg>
				</button>

				<button
					type="button"
					class="btn btn-icon"
					aria-label="Limpiar selección"
					title="Limpiar selección"
					disabled={downloadDisabled}
					onclick={() => dispatch({ type: "RESET_DOWNLOAD" })}
				>
					<svg
						xmlns="http://www.w3.org/2000/svg"
						width="15"
						height="15"
						viewBox="0 0 24 24"
						fill="none"
						stroke="currentColor"
						stroke-width="2"
						stroke-linecap="round"
						stroke-linejoin="round"
					>
						<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8" />
						<path d="M3 3v5h5" />
					</svg>
				</button>
			</div>
		</header>

		<form class="toolbar" onsubmit={handleSubmit}>
			<div class="toolbar-row">
				<div class="search-field-wrap">
					<svg
						class="search-field-icon"
						xmlns="http://www.w3.org/2000/svg"
						width="15"
						height="15"
						viewBox="0 0 24 24"
						fill="none"
						stroke="currentColor"
						stroke-width="2"
						stroke-linecap="round"
						stroke-linejoin="round"
						aria-hidden="true"
					>
						<circle cx="11" cy="11" r="8" />
						<path d="m21 21-4.3-4.3" />
					</svg>
					<input
						type="text"
						id="search-input"
						name="query"
						class="toolbar-search-input"
						placeholder={$activeDocumentStore
							? `Buscar en ${$activeDocumentStore.name}... (Ctrl+B)`
							: "Ingresá tu búsqueda..."}
						value={$model.query}
						oninput={(e) =>
							dispatch({
								type: "SET_QUERY",
								query: (e.currentTarget as HTMLInputElement).value,
							})}
						required
					/>
					{#if $model.isLoading}
						<button
							type="button"
							class="btn btn-cancel btn-xs"
							onclick={() => dispatch({ type: "SEARCH_CANCELLED" })}
						>
							Cancelar
						</button>
					{:else}
						<button type="submit" class="btn search-button btn-xs">
							Buscar
						</button>
					{/if}
				</div>

				<div class="filter-pills">
					{#if $model.hasVectors}
						<label class="pill-control" for="strategy">
							<span class="pill-label">Método</span>
							<select
								id="strategy"
								name="strategy"
								value={$model.strategy}
								onchange={(e) =>
									dispatch({
										type: "SET_STRATEGY",
										strategy: (e.currentTarget as HTMLSelectElement)
											.value as SearchStrategy,
									})}
							>
								<option value="Fts">FTS</option>
								<option value="ReciprocalRankFusion">Híbrida</option>
							</select>
						</label>

						{#if showHybridControls}
							<label class="pill-control" for="k">
								<span class="pill-label">Vecinos</span>
								<input
									type="number"
									id="k"
									name="k"
									class="pill-num"
									min="1"
									max="4096"
									value={$model.k}
									oninput={(e) =>
										dispatch({
											type: "SET_K",
											k: Number(
												(e.currentTarget as HTMLInputElement).value,
											),
										})}
								/>
							</label>

							<label
								class="pill-control pill-slider"
								for="balance"
								title={`FTS: ${$model.pesoFts}% | Semántica: ${$model.pesoSemantic}%`}
							>
								<span class="pill-label">
									FTS {$model.pesoFts} / Sem {$model.pesoSemantic}
								</span>
								<input
									type="range"
									id="balance"
									min="0"
									max="100"
									value={$model.pesoFts}
									oninput={(e) =>
										dispatch({
											type: "SET_BALANCE",
											pesoFts: Number(
												(e.currentTarget as HTMLInputElement).value,
											),
										})}
								/>
							</label>
						{/if}
					{/if}

					<label class="pill-control" for="limit">
						<span class="pill-label">Límite</span>
						<input
							type="number"
							id="limit"
							name="limit"
							class="pill-num"
							min="1"
							placeholder="1000"
							value={$model.limit ?? ""}
							oninput={(e) => {
								const raw = (e.currentTarget as HTMLInputElement).value.trim();
								dispatch({
									type: "SET_LIMIT",
									limit: raw === "" ? null : Number(raw),
								});
							}}
						/>
					</label>
				</div>
			</div>

			{#if $activeDocumentStore && $activeDocumentStore.fields.length > 0}
				<div class="field-chips-bar" aria-label="Columnas disponibles para filtrar">
					<span class="chips-label">Columnas:</span>
					<div class="field-chips-scroll">
						{#each $activeDocumentStore.fields as field (field.name)}
							<button
								type="button"
								class="field-chip"
								class:embedded={field.vec_input}
								title={`Insertar filtro ${field.name}:`}
								onclick={() =>
									dispatch({
										type: "INSERT_FILTER_CHIP",
										field: field.name,
									})}
							>
								{field.name}
							</button>
						{/each}
					</div>
				</div>
			{/if}

			{#if $model.error}
				<div class="error-strip" role="alert">
					<span>{$model.error}</span>
				</div>
			{/if}

			{#if $model.favoritePromptOpen}
				<div class="inline-favorite-bar">
					<input
						type="text"
						placeholder="Nombre para guardar en favoritos..."
						value={$model.favoriteNameDraft}
						oninput={(e) =>
							dispatch({
								type: "SET_FAVORITE_NAME",
								name: (e.currentTarget as HTMLInputElement).value,
							})}
						onkeydown={(e) => {
							if (e.key === "Enter") {
								e.preventDefault();
								dispatch({ type: "SAVE_FAVORITE_CONFIRMED" });
							} else if (e.key === "Escape") {
								dispatch({ type: "CANCEL_FAVORITE_PROMPT" });
							}
						}}
					/>
					<button
						type="button"
						class="btn search-button btn-xs"
						disabled={!$model.favoriteNameDraft.trim()}
						onclick={() => dispatch({ type: "SAVE_FAVORITE_CONFIRMED" })}
					>
						Guardar
					</button>
					<button
						type="button"
						class="btn btn-outline btn-xs"
						onclick={() => dispatch({ type: "CANCEL_FAVORITE_PROMPT" })}
					>
						Cancelar
					</button>
				</div>
			{/if}
		</form>

		<section class="table-stage">
			{#if $model.hasSearched && !$model.isLoading && !$model.error && $model.rows.length === 0}
				<div class="stage-empty">
					<h2>Sin resultados para "{$model.query}"</h2>
					<p>
						{#if $activeDocumentStore}
							No hubo coincidencias en <strong>{$activeDocumentStore.name}</strong>
							({$activeDocumentStore.row_count}
							{$activeDocumentStore.row_count === 1 ? "fila" : "filas"})
						{:else}
							No hubo coincidencias para esta búsqueda
						{/if}
						{#if $model.elapsedMs !== null}
							&middot; {$model.elapsedMs} ms
						{/if}
					</p>
				</div>
			{:else if !$model.hasSearched && !$model.isLoading && $model.columns.length === 0}
				<div class="stage-empty">
					<p class="stage-hint">
						Escribí una búsqueda arriba o hacé clic en una columna para filtrar
						{#if $activeDocumentStore}
							en <strong>{$activeDocumentStore.name}</strong>
						{/if}.
					</p>
				</div>
			{:else}
				<Table
					columns={$model.columns}
					columnOrder={$model.columnOrder}
					rows={visibleRows}
					totalRows={$model.rows.length}
					statusMessage={$model.statusMessage}
					isLoading={$model.isLoading}
					page={$model.page}
					pageSize={$model.pageSize}
					pageSizeOptions={PAGE_SIZE_OPTIONS}
					totalPages={pageCount}
					rowOffset={$model.page * $model.pageSize}
					expandedCells={$model.expandedCells}
					hiddenColumnIndices={$model.hiddenColumnIndices}
					selectedColumns={$model.selectedColumns}
					selectedRows={$model.selectedRows}
					onPageChange={(page) => dispatch({ type: "SET_PAGE", page })}
					onPageSizeChange={(pageSize) =>
						dispatch({ type: "SET_PAGE_SIZE", pageSize })}
					onToggleColumn={(columnIndex) =>
						dispatch({ type: "TOGGLE_COLUMN", columnIndex })}
					onToggleColumnVisibility={(columnIndex) =>
						dispatch({ type: "TOGGLE_COLUMN_VISIBILITY", columnIndex })}
					onReorderColumn={(fromColIndex, toColIndex) =>
						dispatch({ type: "REORDER_COLUMN", fromColIndex, toColIndex })}
					onResetColumnOrder={() => dispatch({ type: "RESET_COLUMN_ORDER" })}
					onToggleRow={(rowIndex, shiftKey) =>
						dispatch({ type: "TOGGLE_ROW", rowIndex, shiftKey })}
					onTogglePageRows={() => dispatch({ type: "TOGGLE_PAGE_ROWS" })}
					onToggleCell={(key) => dispatch({ type: "TOGGLE_CELL", key })}
					onInspectRow={(rowIndex) =>
						dispatch({ type: "OPEN_ROW_DRAWER", rowIndex })}
				/>
			{/if}
		</section>

		{#if inspectedRow && $model.inspectedRowIndex !== null}
			<RowDrawer
				columns={$model.columns}
				row={inspectedRow}
				rowNumber={$model.inspectedRowIndex + 1}
				onClose={() => dispatch({ type: "CLOSE_ROW_DRAWER" })}
			/>
		{/if}
	{/if}
</main>

<style>
.search-workspace {
	display: flex;
	flex-direction: column;
	flex: 1;
	min-height: 0;
	width: 100%;
	background: var(--surface-canvas);
	overflow: hidden;
}

.onboarding-wrap {
	flex: 1;
	display: flex;
	align-items: center;
	justify-content: center;
	padding: 2rem;
}

.onboarding-card {
	max-width: 30rem;
	padding: 2.25rem 2rem;
	background: var(--surface-canvas);
	border: 1px solid var(--border-subtle);
	border-radius: 10px;
	box-shadow: var(--my-shadow);
	text-align: center;
}

.onboarding-card h1 {
	font-size: 1.25rem;
	color: var(--text-primary);
	margin-bottom: 0.6rem;
}

.onboarding-card p {
	color: var(--text-muted);
	font-size: 0.9rem;
	line-height: 1.5;
	margin-bottom: 1.25rem;
}

.onboarding-cta {
	display: inline-flex;
	align-items: center;
	text-decoration: none;
}

.reopen-list {
	display: flex;
	flex-wrap: wrap;
	justify-content: center;
	gap: 0.5rem;
}

/* Top sub-header */
.workspace-header {
	display: flex;
	align-items: center;
	justify-content: space-between;
	gap: 0.85rem;
	padding: 0.65rem 1.15rem;
	border-bottom: 1px solid var(--border-hairline);
	background: var(--surface-canvas);
	flex-shrink: 0;
	flex-wrap: wrap;
}

.header-left {
	display: flex;
	align-items: center;
	gap: 0.85rem;
	min-width: 0;
	flex-wrap: wrap;
}

.dataset-title {
	font-size: 1.14rem;
	font-weight: 700;
	color: var(--text-primary);
	letter-spacing: -0.01em;
}

.dataset-meta {
	display: inline-flex;
	align-items: center;
	gap: 0.45rem;
	font-size: 0.88rem;
	color: var(--text-muted);
	font-variant-numeric: tabular-nums;
	flex-wrap: wrap;
}

.meta-dot {
	color: var(--border-strong);
}

.mode-pill {
	font-size: 0.82rem;
	font-weight: 600;
	padding: 0.14rem 0.55rem;
	border-radius: 999px;
	background: var(--surface-hover);
	color: var(--text-secondary);
}

.mode-pill.hybrid {
	background: var(--accent-tint);
	color: var(--my-dark-green);
}

.model-pill {
	font-family: var(--font-mono);
	font-size: 0.8rem;
	padding: 0.14rem 0.55rem;
	border-radius: 999px;
	background: var(--surface-subtle);
	color: var(--text-muted);
	border: 1px solid var(--border-subtle);
}

.header-actions {
	display: flex;
	align-items: center;
	gap: 0.45rem;
	flex-shrink: 0;
}

.btn-outline {
	background: var(--surface-canvas);
	color: var(--text-primary);
	border: 1px solid var(--border-subtle);
}

.btn-outline:hover:not(:disabled) {
	background: var(--surface-hover);
	border-color: var(--border-strong);
}

.btn-sm {
	height: 38px;
	padding: 0 0.85rem;
	font-size: 0.9rem;
}

.btn-xs {
	height: 30px;
	padding: 0 0.8rem;
	font-size: 0.88rem;
	border-radius: 6px;
}

.export-meta {
	font-size: 0.8rem;
	color: var(--my-dark-green);
	background: var(--accent-tint);
	padding: 0.1rem 0.45rem;
	border-radius: 999px;
	font-weight: 600;
}

.saved-badge {
	font-size: 0.84rem;
	font-weight: 600;
	color: var(--my-dark-green);
	background: var(--accent-tint);
	border: 1px solid var(--accent-border);
	padding: 0.24rem 0.65rem;
	border-radius: 999px;
}

/* Compact search + filter toolbar */
.toolbar {
	display: flex;
	flex-direction: column;
	gap: 0.55rem;
	padding: 0.6rem 1.15rem;
	border-bottom: 1px solid var(--border-subtle);
	background: var(--surface-canvas);
	flex-shrink: 0;
}

.toolbar-row {
	display: flex;
	align-items: center;
	gap: 0.6rem;
	flex-wrap: wrap;
}

.search-field-wrap {
	display: flex;
	align-items: center;
	gap: 0.45rem;
	flex: 1 1 20rem;
	min-width: 15rem;
	height: 40px;
	padding: 0 0.35rem 0 0.75rem;
	background: var(--surface-subtle);
	border: 1px solid var(--border-subtle);
	border-radius: 8px;
	transition: border-color 140ms ease, background-color 140ms ease, box-shadow 140ms ease;
}

.search-field-wrap:focus-within {
	background: var(--surface-canvas);
	border-color: var(--my-green);
	box-shadow: 0 0 0 2px rgba(46, 125, 82, 0.12);
}

.search-field-icon {
	color: var(--text-muted);
	flex-shrink: 0;
}

.toolbar-search-input {
	flex: 1;
	min-width: 0;
	border: none !important;
	background: transparent !important;
	box-shadow: none !important;
	padding: 0 0.3rem !important;
	height: 100%;
	font-size: 0.96rem;
	color: var(--text-primary);
}

.toolbar-search-input::placeholder {
	color: var(--text-muted);
}

.btn-cancel {
	background: #dc2626;
	color: white;
	border-color: #dc2626;
}

.btn-cancel:hover {
	background: #b91c1c;
}

.filter-pills {
	display: flex;
	align-items: center;
	gap: 0.45rem;
	flex-wrap: wrap;
}

.pill-control {
	display: inline-flex;
	align-items: center;
	gap: 0.4rem;
	height: 40px;
	margin: 0;
	padding: 0 0.65rem;
	background: var(--surface-canvas);
	border: 1px solid var(--border-subtle);
	border-radius: 8px;
	font-size: 0.88rem;
	font-weight: 500;
	color: var(--text-secondary);
}

.pill-label {
	color: var(--text-muted);
	white-space: nowrap;
	font-size: 0.84rem;
}

.pill-control select,
.pill-control .pill-num {
	width: auto;
	border: none;
	background: transparent;
	padding: 0;
	font-size: 0.9rem;
	font-weight: 600;
	color: var(--text-primary);
	box-shadow: none;
}

.pill-control select {
	cursor: pointer;
	padding-right: 0.2rem;
}

.pill-control .pill-num {
	width: 4.1rem;
	text-align: right;
	font-variant-numeric: tabular-nums;
}

.pill-slider input[type="range"] {
	width: 5.5rem;
	accent-color: var(--my-green);
	cursor: pointer;
}

/* Column filter chips strip */
.field-chips-bar {
	display: flex;
	align-items: center;
	gap: 0.5rem;
	min-width: 0;
}

.chips-label {
	font-size: 0.84rem;
	color: var(--text-muted);
	flex-shrink: 0;
}

.field-chips-scroll {
	display: flex;
	align-items: center;
	gap: 0.35rem;
	overflow-x: auto;
	scrollbar-width: none;
	padding-bottom: 1px;
}

.field-chips-scroll::-webkit-scrollbar {
	display: none;
}

.field-chip {
	font-family: var(--font-mono);
	font-size: 0.82rem;
	padding: 0.18rem 0.55rem;
	border-radius: 999px;
	border: 1px solid var(--border-subtle);
	background: var(--surface-subtle);
	color: var(--text-secondary);
	white-space: nowrap;
	cursor: pointer;
	transition: border-color 120ms ease, background-color 120ms ease, color 120ms ease;
}

.field-chip:hover {
	border-color: var(--my-green);
	background: var(--accent-tint);
	color: var(--my-dark-green);
}

.field-chip.embedded {
	border-color: var(--accent-border);
	background: var(--accent-tint);
	color: var(--my-dark-green);
}

.error-strip {
	background: #fef2f2;
	border: 1px solid #fecaca;
	color: #991b1b;
	padding: 0.45rem 0.7rem;
	border-radius: 6px;
	font-size: 0.82rem;
}

.inline-favorite-bar {
	display: flex;
	align-items: center;
	gap: 0.45rem;
	padding: 0.45rem 0.6rem;
	background: var(--surface-subtle);
	border: 1px solid var(--border-subtle);
	border-radius: 7px;
}

.inline-favorite-bar input {
	flex: 1;
	min-width: 12rem;
	height: 28px;
	font-size: 0.82rem;
}

/* Main full-viewport table stage */
.table-stage {
	flex: 1;
	min-height: 0;
	display: flex;
	flex-direction: column;
	overflow: hidden;
	background: var(--surface-canvas);
}

.stage-empty {
	flex: 1;
	display: flex;
	flex-direction: column;
	align-items: center;
	justify-content: center;
	padding: 2rem;
	text-align: center;
	color: var(--text-muted);
}

.stage-empty h2 {
	font-size: 1.15rem;
	font-weight: 600;
	color: var(--text-primary);
	margin-bottom: 0.4rem;
}

.stage-empty p {
	font-size: 0.96rem;
	color: var(--text-muted);
}

.stage-hint {
	font-size: 0.98rem;
	color: var(--text-muted);
}
</style>
