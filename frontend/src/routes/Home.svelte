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
	PAGE_SIZE,
	pageRows,
	totalPages,
} from "../lib/search/state";
import type { SearchStrategy } from "../lib/types";

const { model, dispatch, destroy } = createSearchRuntime();
onDestroy(destroy);

const showHybridControls = $derived(
	$model.strategy === "ReciprocalRankFusion",
);
const visibleRows = $derived(pageRows($model));
const pageCount = $derived(totalPages($model));
const exportSelection = $derived(buildExportSelection($model));
const downloadDisabled = $derived(exportSelection.rowIndices.length === 0);
const downloadSummary = $derived.by(() => {
	if (downloadDisabled) return "Descargar CSV";
	const colPart =
		$model.selectedColumns.length > 0
			? `${exportSelection.colIndices.length} col`
			: "todas las col";
	const rowPart = `${exportSelection.rowIndices.length} ${exportSelection.rowIndices.length === 1 ? "fila" : "filas"}`;
	return `Descargar CSV (${colPart} · ${rowPart} · ${exportSelection.weightLabel})`;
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

<main class="main-content">
    {#if !$catalogModel.isLoading && $catalogModel.documents.length === 0}
        <section class="onboarding-card">
            <h1>Todavía no hay datasets cargados</h1>
            <p>
                Cargá un archivo CSV, TSV, JSON o JSONL para indexarlo y empezar a buscar.
            </p>
            <a href="/ingest" class="btn search-button onboarding-cta">
                Cargar primer dataset
            </a>
        </section>
    {:else}
    <HistoryFloating
        onSelectQuery={(query) =>
            dispatch({ type: "SELECT_HISTORY_QUERY", query })}
    />

    <div class="form-container">
        {#if $activeDocumentStore}
            <div class="context-strip">
                <div class="context-summary">
                    <label class="inline-doc-picker" for="search-dataset-select">
                        <span>Dataset:</span>
                        <select
                            id="search-dataset-select"
                            value={$catalogModel.activeName ?? ""}
                            onchange={(e) =>
                                selectDocument(
                                    (e.currentTarget as HTMLSelectElement).value || null,
                                )}
                        >
                            {#each $catalogModel.documents as doc (doc.name)}
                                <option value={doc.name}>{doc.name}</option>
                            {/each}
                        </select>
                    </label>
                    <span class="dot">&middot;</span>
                    <span>
                        {$activeDocumentStore.row_count}
                        {$activeDocumentStore.row_count === 1 ? "fila" : "filas"}
                    </span>
                    <span class="dot">&middot;</span>
                    <span>{formatBytes($activeDocumentStore.size_bytes)}</span>
                    <span class="dot">&middot;</span>
                    <span
                        class="mode-badge"
                        class:hybrid={$activeDocumentStore.vec_count > 0}
                    >
                        {indexModeLabel($activeDocumentStore)}
                    </span>
                    {#if $activeDocumentStore.vec_count > 0}
                        <span class="dot">&middot;</span>
                        <span
                            class="model-badge"
                            title="Modelo de embeddings usado en este dataset"
                        >
                            {$activeDocumentStore.embedding_model}
                        </span>
                    {/if}
                </div>
                {#if $activeDocumentStore.fields.length > 0}
                    <div class="field-chips" aria-label="Columnas disponibles para filtrar">
                        <span class="chips-label">Columnas:</span>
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
                {/if}
            </div>
        {/if}

        <form onsubmit={handleSubmit}>
            <div class="config-options">
                {#if $model.hasVectors}
                    <div class="search-group">
                        <label for="strategy">Método de Búsqueda:</label>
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
                            <option value="Fts">Full Text Search (solo texto)</option>
                            <option value="ReciprocalRankFusion">Híbrida (FTS + Vectores)</option>
                        </select>
                    </div>

                    {#if showHybridControls}
                        <div class="search-group">
                            <label for="k">N° de Vecinos:</label>
                            <input
                                type="number"
                                id="k"
                                name="k"
                                min="1"
                                max="4096"
                                value={$model.k}
                                oninput={(e) =>
                                    dispatch({
                                        type: "SET_K",
                                        k: Number(
                                            (e.currentTarget as HTMLInputElement)
                                                .value,
                                        ),
                                    })}
                            />
                        </div>

                        <div class="search-group">
                            <label for="balance">Pesos:</label>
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
                                            (e.currentTarget as HTMLInputElement)
                                                .value,
                                        ),
                                    })}
                            />
                            <p>
                                FTS: {$model.pesoFts} | Semantic: {$model.pesoSemantic}
                            </p>
                        </div>
                    {/if}
                {/if}

                <div class="search-group">
                    <label for="limit">Límite de resultados:</label>
                    <input
                        type="number"
                        id="limit"
                        name="limit"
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
                </div>
            </div>

            <div class="search-group search-bar full-width">
                <label for="search-input">Búsqueda:</label>
                <input
                    type="text"
                    id="search-input"
                    name="query"
                    placeholder="Ingresa tu busqueda..."
                    value={$model.query}
                    oninput={(e) =>
                        dispatch({
                            type: "SET_QUERY",
                            query: (e.currentTarget as HTMLInputElement).value,
                        })}
                    required
                />
            </div>

            {#if $model.error}
                <div class="error-box">
                    <p>{$model.error}</p>
                </div>
            {/if}

            <div class="button-container">
                {#if $model.isLoading}
                    <button
                        type="button"
                        class="btn btn-cancel"
                        onclick={() => dispatch({ type: "SEARCH_CANCELLED" })}
                    >
                        Cancelar
                    </button>
                {:else}
                    <button type="submit" class="btn search-button">
                        Buscar
                    </button>
                {/if}

                <button
                    type="button"
                    class="btn search-button"
                    disabled={downloadDisabled}
                    onclick={() => dispatch({ type: "DOWNLOAD_CSV_REQUESTED" })}
                >
                    {downloadSummary}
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
                        width="18"
                        height="18"
                        viewBox="0 0 24 24"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="2"
                        stroke-linecap="round"
                        stroke-linejoin="round"
                        ><path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8" /><path d="M3 3v5h5" /></svg
                    >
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
                        width="18"
                        height="18"
                        viewBox="0 0 24 24"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="2"
                        stroke-linecap="round"
                        stroke-linejoin="round"
                        ><path d="M11.525 2.295a.53.53 0 0 1 .95 0l2.31 4.679a2.123 2.123 0 0 0 1.595 1.16l5.166.756a.53.53 0 0 1 .294.904l-3.736 3.638a2.123 2.123 0 0 0-.611 1.878l.882 5.14a.53.53 0 0 1-.771.56l-4.618-2.428a2.122 2.122 0 0 0-1.973 0L6.396 21.01a.53.53 0 0 1-.77-.56l.881-5.139a2.122 2.122 0 0 0-.611-1.879L2.16 9.795a.53.53 0 0 1 .294-.906l5.165-.755a2.122 2.122 0 0 0 1.597-1.16z" /></svg
                    >
                </button>

                {#if $model.favoriteSaved}
                    <span class="saved-badge">Guardado en favoritos</span>
                {/if}
            </div>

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
                        class="btn search-button"
                        disabled={!$model.favoriteNameDraft.trim()}
                        onclick={() => dispatch({ type: "SAVE_FAVORITE_CONFIRMED" })}
                    >
                        Guardar
                    </button>
                    <button
                        type="button"
                        class="btn btn-secondary"
                        onclick={() => dispatch({ type: "CANCEL_FAVORITE_PROMPT" })}
                    >
                        Cancelar
                    </button>
                </div>
            {/if}
        </form>
    </div>

    <div>
        {#if $model.hasSearched && !$model.isLoading && !$model.error && $model.rows.length === 0}
            <section class="empty-results-card">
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
            </section>
        {/if}

        <Table
            columns={$model.columns}
            columnOrder={$model.columnOrder}
            rows={visibleRows}
            statusMessage={$model.statusMessage}
            isLoading={$model.isLoading}
            page={$model.page}
            totalPages={pageCount}
            rowOffset={$model.page * PAGE_SIZE}
            expandedCells={$model.expandedCells}
            hiddenColumnIndices={$model.hiddenColumnIndices}
            selectedColumns={$model.selectedColumns}
            selectedRows={$model.selectedRows}
            onPageChange={(page) => dispatch({ type: "SET_PAGE", page })}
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
    </div>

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
    .onboarding-card {
        max-width: 34rem;
        margin: 4rem auto;
        padding: 2.5rem 2rem;
        background: white;
        border: 1px solid #dfe3e8;
        border-radius: var(--my-border-radius);
        box-shadow: var(--my-shadow);
        text-align: center;
    }

    .onboarding-card h1 {
        font-size: 1.5rem;
        color: var(--my-dark-gray);
        margin-bottom: 0.75rem;
    }

    .onboarding-card p {
        color: var(--my-mid-gray);
        font-size: 0.95rem;
        line-height: 1.5;
        margin-bottom: 1.5rem;
    }

    .onboarding-cta {
        display: inline-flex;
        align-items: center;
        text-decoration: none;
    }

    .context-strip {
        display: flex;
        flex-direction: column;
        gap: 0.6rem;
        padding: 0.75rem 0.95rem;
        margin-bottom: 1rem;
        background: #f6f8fa;
        border: 1px solid #e2e6eb;
        border-radius: 8px;
    }

    .context-summary {
        display: flex;
        align-items: center;
        gap: 0.55rem;
        flex-wrap: wrap;
        font-size: 0.85rem;
        color: var(--my-dark-gray);
    }

    .inline-doc-picker {
        display: inline-flex;
        align-items: center;
        gap: 0.45rem;
        margin: 0;
        font-weight: 600;
        color: var(--my-dark-gray);
    }

    .inline-doc-picker select {
        width: auto;
        min-width: 11rem;
        padding: 0.3rem 0.6rem;
        font-size: 0.85rem;
        font-weight: 600;
        background: white;
        border: 1px solid #cbd2d9;
        border-radius: 6px;
        color: var(--my-dark-gray);
    }

    .mode-badge {
        font-size: 0.75rem;
        font-weight: 600;
        padding: 0.16rem 0.55rem;
        border-radius: 999px;
        background: #e9edf2;
        color: var(--my-dark-gray);
    }

    .mode-badge.hybrid {
        background: #e2efe7;
        color: var(--my-dark-green);
    }

    .model-badge {
        font-family: var(--font-mono);
        font-size: 0.74rem;
        padding: 0.14rem 0.5rem;
        border-radius: 999px;
        background: #eef2f6;
        color: var(--my-dark-gray);
        border: 1px solid #d8dee6;
    }

    .dot {
        color: var(--my-mid-gray);
    }

    .field-chips {
        display: flex;
        align-items: center;
        gap: 0.35rem;
        flex-wrap: wrap;
    }

    .chips-label {
        font-size: 0.78rem;
        color: var(--my-mid-gray);
        margin-right: 0.15rem;
    }

    .field-chip {
        font-family: var(--font-mono);
        font-size: 0.75rem;
        padding: 0.15rem 0.48rem;
        border-radius: 999px;
        border: 1px solid #d5dbe2;
        background: white;
        color: var(--my-dark-gray);
        cursor: pointer;
        transition: border-color 0.15s ease, background-color 0.15s ease;
    }

    .field-chip:hover {
        border-color: var(--my-dark-green);
        background: #e9f5ee;
    }

    .field-chip.embedded {
        border-color: #a8d5ba;
        background: #eef8f2;
        color: var(--my-dark-green);
    }

    .empty-results-card {
        max-width: 36rem;
        margin: 2rem auto;
        padding: 1.75rem 1.5rem;
        background: white;
        border: 1px solid #e2e6eb;
        border-radius: var(--my-border-radius);
        text-align: center;
    }

    .empty-results-card h2 {
        font-size: 1.1rem;
        color: var(--my-dark-gray);
        margin-bottom: 0.4rem;
    }

    .empty-results-card p {
        font-size: 0.88rem;
        color: var(--my-mid-gray);
    }

    .form-container {
        max-width: 100%;
        margin: 1rem 2rem auto;
        background-color: white;
        padding: 20px;
        border: 1px solid var(--my-light-gray);
        border-radius: var(--my-border-radius);
        box-shadow: var(--my-shadow);
    }

    .form-container input[type="text"],
    .form-container input[type="number"],
    .form-container select {
        width: 100%;
        padding: 12px;
        border-radius: 8px;
        border: 1px solid rgba(0, 0, 0, 0.1);
        background-color: rgba(0, 0, 0, 0.02);
        font-size: 15px;
        transition: all 0.2s ease;
    }

    .form-container input[type="text"]:focus,
    .form-container input[type="number"]:focus,
    .form-container select:focus {
        outline: none;
        border-color: var(--my-green);
        box-shadow: var(--my-shadow);
    }

    .config-options {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(250px, 1fr));
        gap: 1rem;
    }

    @media (max-width: 768px) {
        .config-options {
            grid-template-columns: 1fr;
        }
    }

    .search-group label {
        display: block;
        margin-bottom: 8px;
        font-size: 18px;
        font-weight: 500;
        color: var(--my-mid-gray);
    }

    .search-group {
        position: relative;
        flex-direction: column;
        padding-top: 15px;
    }

    .search-group [type="range"] {
        width: 100%;
    }

    .search-bar {
        margin-top: 2rem;
        font-size: 1.25rem;
        padding: 1rem;
        width: 100%;
        box-sizing: border-box;
    }

    .search-bar.full-width {
        width: 100%;
    }

    .error-box {
        box-shadow: var(--my-popup-shadow);
        background-color: #fee2e2;
        color: #b91c1c;
        padding: 12px;
        border-radius: 6px;
        margin-bottom: 16px;
        display: flex;
        align-items: center;
    }

    .button-container {
        display: flex;
        align-items: center;
        gap: 0.5rem;
        margin-top: 0.5rem;
        flex-wrap: wrap;
    }

    .saved-badge {
        font-size: 0.82rem;
        font-weight: 600;
        color: var(--my-dark-green);
        background: #e2efe7;
        padding: 0.3rem 0.65rem;
        border-radius: 999px;
    }

    .inline-favorite-bar {
        display: flex;
        align-items: center;
        gap: 0.5rem;
        margin-top: 0.75rem;
        padding: 0.65rem 0.75rem;
        background: #f6f8fa;
        border: 1px solid #dfe3e8;
        border-radius: 8px;
        flex-wrap: wrap;
    }

    .inline-favorite-bar input {
        flex: 1;
        min-width: 14rem;
    }

    .btn-secondary {
        background: white;
        color: var(--my-dark-gray);
        border: 1px solid #d0d5dd;
    }

    .btn-secondary:hover {
        background: var(--my-light-gray);
    }

    .btn-cancel {
        background-color: #dc3545;
        color: white;
    }

    .btn-cancel:hover {
        background-color: #c82333;
    }
</style>
