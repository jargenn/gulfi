<script lang="ts">
import Empty from "./Empty.svelte";
import { buildHistorySearchUrl, filterHistoryItems } from "./history/state";
import type { History } from "./api/types";
import { getBgColor } from "./utils";

let {
	items,
	isLoading = false,
	onDelete,
}: {
	items: History[];
	isLoading?: boolean;
	onDelete: (id: number, query: string) => void;
} = $props();

const strategyLabels = {
	Fts: "Full Text Search",
	Semantic: "Búsqueda semántica",
	ReciprocalRankFusion: "ReciprocalRankFusion",
};

let expandedIds = $state<number[]>([]);
let queryFilter = $state("");
let strategyFilter = $state<"" | History["strategy"]>("");
let dateFilter = $state("");

const hasActiveFilters = $derived(
	Boolean(queryFilter.trim() || strategyFilter || dateFilter.trim()),
);

const filteredItems = $derived(
	filterHistoryItems(items, {
		query: queryFilter,
		strategy: strategyFilter,
		date: dateFilter,
	}),
);

function clearFilters() {
	queryFilter = "";
	strategyFilter = "";
	dateFilter = "";
}

function isExpanded(id: number): boolean {
	return expandedIds.includes(id);
}

function toggleExpand(id: number) {
	if (expandedIds.includes(id)) {
		expandedIds = expandedIds.filter((item) => item !== id);
	} else {
		expandedIds = [...expandedIds, id];
	}
}

function handleRowClick(event: MouseEvent, id: number) {
	const target = event.target as HTMLElement | null;
	if (target?.closest("button, a")) return;
	if (window.getSelection()?.toString()) return;
	toggleExpand(id);
}

function ftsPercent(item: History): number {
	const total = item.peso_fts + item.peso_semantic;
	if (total <= 0) return 100;
	return Math.round((item.peso_fts / total) * 100);
}

function semanticPercent(item: History): number {
	const total = item.peso_fts + item.peso_semantic;
	if (total <= 0) return 0;
	return Math.round((item.peso_semantic / total) * 100);
}
</script>

{#if isLoading && items.length === 0}
	<div class="history-workspace" aria-busy="true"></div>
{:else if items.length > 0}
	<div class="history-workspace">
		<header class="history-header-bar">
			<div class="header-left">
				<h1 class="history-heading">Historial de búsquedas</h1>
				<span class="count-pill">
					{items.length}
					{items.length === 1 ? "búsqueda" : "búsquedas"}
				</span>
			</div>
		</header>

		<div class="history-table-viewport">
			<table class="history-table">
				<thead>
					<tr class="header-row">
						<th scope="col" class="expand-col" aria-label="Expandir"></th>
						<th scope="col">Búsqueda</th>
						<th scope="col" class="strategy-col">Estrategia</th>
						<th scope="col" class="date-col">Fecha</th>
						<th scope="col" class="actions-col">Acciones</th>
					</tr>
					<tr class="filter-row">
						<th class="expand-col" aria-hidden="true"></th>
						<th>
							<div class="col-filter-wrap">
								<svg
									class="col-filter-icon"
									xmlns="http://www.w3.org/2000/svg"
									width="13"
									height="13"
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
									class="col-filter-input with-icon"
									placeholder="Filtrar búsqueda o filtros..."
									aria-label="Filtrar por búsqueda"
									bind:value={queryFilter}
								/>
							</div>
						</th>
						<th class="strategy-col">
							<select
								class="col-filter-select"
								aria-label="Filtrar por estrategia"
								bind:value={strategyFilter}
							>
								<option value="">Todas</option>
								<option value="Fts">{strategyLabels.Fts}</option>
								<option value="ReciprocalRankFusion">
									{strategyLabels.ReciprocalRankFusion}
								</option>
							</select>
						</th>
						<th class="date-col">
							<input
								type="text"
								class="col-filter-input"
								placeholder="Filtrar fecha..."
								aria-label="Filtrar por fecha"
								bind:value={dateFilter}
							/>
						</th>
						<th class="actions-col">
							{#if hasActiveFilters}
								<button
									type="button"
									class="clear-filters-btn"
									onclick={clearFilters}
								>
									Limpiar
								</button>
							{/if}
						</th>
					</tr>
				</thead>
				<tbody>
					{#if filteredItems.length === 0}
						<tr class="empty-filter-row">
							<td colspan="5" class="empty-filter-cell">
								<span>No hay búsquedas que coincidan con los filtros.</span>
								<button
									type="button"
									class="clear-filters-btn"
									onclick={clearFilters}
								>
									Limpiar filtros
								</button>
							</td>
						</tr>
					{/if}
					{#each filteredItems as item (item.id)}
						{@const expanded = isExpanded(item.id)}
						<tr
							class="summary-row"
							class:expanded
							onclick={(e) => handleRowClick(e, item.id)}
						>
							<td class="expand-cell">
								<button
									type="button"
									class="expand-btn"
									aria-expanded={expanded}
									aria-label={expanded
										? `Ocultar detalles de ${item.query}`
										: `Ver detalles de ${item.query}`}
									onclick={() => toggleExpand(item.id)}
								>
									<svg
										class="chevron"
										class:rotated={expanded}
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
										<path d="m9 18 6-6-6-6" />
									</svg>
								</button>
							</td>
							<td class="query-cell">
								<span class="query-primary">{item.query}</span>
								{#if item.filters}
									<span class="filter-badge" title={`Filtros: ${item.filters}`}>
										con filtros
									</span>
								{/if}
							</td>
							<td class="strategy-cell">
								<span class="strategy-tag {getBgColor(item.strategy)}">
									{strategyLabels[item.strategy]}
								</span>
							</td>
							<td class="date-cell">{item.fecha}</td>
							<td class="actions-cell">
								<a
									href={buildHistorySearchUrl(item)}
									class="btn search-button btn-xs"
								>
									Buscar
								</a>
								<button
									type="button"
									class="btn delete-button btn-xs"
									onclick={() => onDelete(item.id, item.query)}
								>
									Borrar
								</button>
							</td>
						</tr>

						{#if expanded}
							<tr class="detail-row">
								<td colspan="5" class="detail-cell">
									<dl class="detail-grid">
										<div class="detail-entry">
											<dt>Consulta completa</dt>
											<dd class="mono-val">{item.query}</dd>
										</div>
										<div class="detail-entry">
											<dt>Filtros</dt>
											<dd>
												{#if item.filters}
													<code class="filter-code">{item.filters}</code>
												{:else}
													<span class="muted-val">Ninguno</span>
												{/if}
											</dd>
										</div>
										<div class="detail-entry">
											<dt>Dataset</dt>
											<dd>{item.doc}</dd>
										</div>
										<div class="detail-entry">
											<dt>Nº Vecinos</dt>
											<dd class="tabular-val">{item.neighbors}</dd>
										</div>
										<div class="detail-entry">
											<dt>Pesos de búsqueda</dt>
											<dd class="weights-inline tabular-val">
												{#if item.peso_fts + item.peso_semantic > 0}
													<span>FTS: {ftsPercent(item)}%</span>
													<span class="sep">&middot;</span>
													<span>Semántica: {semanticPercent(item)}%</span>
												{:else}
													<span>FTS: 100%</span>
												{/if}
											</dd>
										</div>
									</dl>
								</td>
							</tr>
						{/if}
					{/each}
				</tbody>
			</table>
		</div>

		<footer class="history-footer">
			<span>
				{#if hasActiveFilters}
					Mostrando {filteredItems.length} de {items.length}
					{items.length === 1 ? "búsqueda" : "búsquedas"}
				{:else}
					Total: {items.length}
					{items.length === 1 ? "búsqueda" : "búsquedas"}
				{/if}
			</span>
			<span class="footer-hint">Hacé clic en una fila para ver los detalles</span>
		</footer>
	</div>
{:else}
	<Empty
		titulo="Tienes el historial vacío"
		motivo="Parece que todavía no realizaste ninguna búsqueda."
		solucion="Empezá explorando y realizá una búsqueda."
	/>
{/if}

<style>
.history-workspace {
	display: flex;
	flex-direction: column;
	flex: 1;
	min-height: 0;
	height: 100%;
	background: var(--surface-canvas);
	overflow: hidden;
}

.history-header-bar {
	display: flex;
	align-items: center;
	justify-content: space-between;
	gap: 0.75rem;
	padding: 0.6rem 1rem;
	border-bottom: 1px solid var(--border-subtle);
	background: var(--surface-canvas);
	flex-shrink: 0;
	flex-wrap: wrap;
}

.header-left {
	display: flex;
	align-items: center;
	gap: 0.6rem;
}

.history-heading {
	font-size: 1.14rem;
	font-weight: 700;
	color: var(--text-primary);
	margin: 0;
}

.count-pill {
	font-size: 0.84rem;
	font-weight: 600;
	color: var(--text-muted);
	background: var(--surface-hover);
	padding: 0.16rem 0.6rem;
	border-radius: 999px;
	font-variant-numeric: tabular-nums;
}

.history-table-viewport {
	flex: 1;
	min-height: 0;
	width: 100%;
	overflow: auto;
}

.history-table {
	width: 100%;
	border-collapse: separate;
	border-spacing: 0;
	font-size: 0.94rem;
	font-variant-numeric: tabular-nums;
}

.history-table thead {
	position: sticky;
	top: 0;
	z-index: 4;
}

.history-table thead .header-row th {
	text-align: left;
	padding: 0.65rem 0.9rem 0.45rem;
	font-size: 0.86rem;
	font-weight: 600;
	color: var(--text-secondary);
	background: var(--surface-subtle);
	border-bottom: 1px solid var(--border-hairline);
	white-space: nowrap;
}

.history-table thead .filter-row th {
	text-align: left;
	padding: 0.4rem 0.9rem 0.55rem;
	background: var(--surface-subtle);
	border-bottom: 1px solid var(--border-subtle);
	vertical-align: middle;
}

.col-filter-wrap {
	position: relative;
	display: flex;
	align-items: center;
}

.col-filter-icon {
	position: absolute;
	left: 0.55rem;
	color: var(--text-muted);
	pointer-events: none;
}

.col-filter-input,
.col-filter-select {
	height: 30px;
	padding: 0 0.55rem;
	font-size: 0.84rem;
	font-weight: 400;
	border-radius: 6px;
	background: var(--surface-canvas);
}

.col-filter-input.with-icon {
	padding-left: 1.8rem;
}

.clear-filters-btn {
	height: 28px;
	padding: 0 0.6rem;
	border: 1px solid var(--border-subtle);
	border-radius: 6px;
	background: var(--surface-canvas);
	color: var(--text-secondary);
	font-size: 0.8rem;
	font-weight: 500;
	cursor: pointer;
	transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
}

.clear-filters-btn:hover {
	background: var(--surface-hover);
	border-color: var(--border-strong);
	color: var(--text-primary);
}

.empty-filter-cell {
	padding: 2rem 1rem;
	text-align: center;
	color: var(--text-muted);
	font-size: 0.92rem;
	border-bottom: 1px solid var(--border-hairline);
}

.empty-filter-cell .clear-filters-btn {
	margin-left: 0.6rem;
}

.expand-col,
.expand-cell {
	width: 2.5rem;
	padding-left: 0.75rem !important;
	padding-right: 0.25rem !important;
	text-align: center;
}

.strategy-col {
	width: 12.5rem;
}

.date-col {
	width: 11rem;
}

.actions-col {
	width: 10rem;
	text-align: right !important;
}

.summary-row {
	cursor: pointer;
	transition: background-color 80ms ease;
}

.summary-row:hover {
	background: var(--surface-subtle);
}

.summary-row.expanded {
	background: var(--surface-subtle);
}

.summary-row td {
	padding: 0.68rem 0.9rem;
	border-bottom: 1px solid var(--border-hairline);
	vertical-align: middle;
	color: var(--text-primary);
}

.expand-btn {
	display: inline-flex;
	align-items: center;
	justify-content: center;
	width: 24px;
	height: 24px;
	border: none;
	border-radius: 5px;
	background: transparent;
	color: var(--text-muted);
	cursor: pointer;
	transition: background-color 120ms ease, color 120ms ease;
}

.expand-btn:hover {
	background: var(--surface-hover);
	color: var(--text-primary);
}

.chevron {
	transition: transform 140ms ease;
}

.chevron.rotated {
	transform: rotate(90deg);
}

.query-cell {
	max-width: 32rem;
}

.query-primary {
	font-weight: 600;
	color: var(--text-primary);
	word-break: break-word;
}

.filter-badge {
	display: inline-block;
	margin-left: 0.45rem;
	padding: 0.08rem 0.42rem;
	font-size: 0.7rem;
	font-weight: 500;
	border-radius: 999px;
	background: var(--surface-hover);
	color: var(--text-muted);
	border: 1px solid var(--border-subtle);
	vertical-align: middle;
}

.strategy-cell {
	white-space: nowrap;
}

.date-cell {
	color: var(--text-muted) !important;
	font-size: 0.9rem;
	white-space: nowrap;
}

.actions-cell {
	text-align: right;
	white-space: nowrap;
}

.actions-cell .btn + .btn {
	margin-left: 0.4rem;
}

.btn-xs {
	height: 30px;
	padding: 0 0.75rem;
	font-size: 0.86rem;
	border-radius: 6px;
}

/* Expanded inline details row */
.detail-row .detail-cell {
	padding: 0.9rem 1.15rem 1rem 3.5rem;
	background: #fafbfc;
	border-bottom: 1px solid var(--border-subtle);
}

.detail-grid {
	display: grid;
	grid-template-columns: repeat(auto-fit, minmax(12rem, 1fr));
	gap: 0.85rem 1.5rem;
	margin: 0;
}

.detail-entry {
	display: flex;
	flex-direction: column;
	gap: 0.25rem;
}

.detail-entry dt {
	font-size: 0.78rem;
	font-weight: 600;
	text-transform: uppercase;
	letter-spacing: 0.03em;
	color: var(--text-muted);
}

.detail-entry dd {
	font-size: 0.92rem;
	font-weight: 500;
	color: var(--text-primary);
	margin: 0;
	word-break: break-word;
}

.mono-val,
.filter-code {
	font-family: var(--font-mono);
	font-size: 0.88rem;
}

.filter-code {
	background: var(--surface-canvas);
	border: 1px solid var(--border-subtle);
	border-radius: 4px;
	padding: 0.1rem 0.4rem;
}

.muted-val {
	color: var(--text-muted);
	font-weight: 400;
}

.tabular-val {
	font-variant-numeric: tabular-nums;
}

.weights-inline {
	display: inline-flex;
	align-items: center;
	gap: 0.35rem;
}

.sep {
	color: var(--border-strong);
}

.history-footer {
	display: flex;
	align-items: center;
	justify-content: space-between;
	gap: 0.75rem;
	padding: 0.55rem 1rem;
	border-top: 1px solid var(--border-subtle);
	background: var(--surface-subtle);
	font-size: 0.88rem;
	color: var(--text-muted);
	flex-shrink: 0;
}

.footer-hint {
	font-size: 0.84rem;
}
</style>
