<script lang="ts">
import { onDestroy } from "svelte";
import Empty from "../lib/Empty.svelte";
import { createFavoritesRuntime } from "../lib/favorites/effects";
import {
	type FavoriteItem,
	type FavoriteSearchDetail,
	filterFavoriteItems,
	formatFavoriteCsv,
} from "../lib/favorites/state";
import { getBgColor } from "../lib/utils";

const { model, dispatch, destroy } = createFavoritesRuntime();
onDestroy(destroy);

const strategyLabels: Record<string, string> = {
	Fts: "Full Text Search",
	Semantic: "Búsqueda semántica",
	ReciprocalRankFusion: "ReciprocalRankFusion",
};

function savedCount(data: string): number {
	const csv = formatFavoriteCsv(data);
	if (!csv) return 0;
	return csv.split("\n").length;
}

function favoriteDetails(fav: FavoriteItem): FavoriteSearchDetail[] {
	if (fav.detalles && fav.detalles.length > 0) return fav.detalles;
	return fav.busquedas.map(([query, strategy]) => ({
		query,
		filters: null,
		strategy,
		peso_fts: 0,
		peso_semantic: 0,
		neighbors: 0,
	}));
}

function ftsPercent(detail: FavoriteSearchDetail): number {
	const total = detail.peso_fts + detail.peso_semantic;
	if (total <= 0) return 100;
	return Math.round((detail.peso_fts / total) * 100);
}

function semanticPercent(detail: FavoriteSearchDetail): number {
	const total = detail.peso_fts + detail.peso_semantic;
	if (total <= 0) return 0;
	return Math.round((detail.peso_semantic / total) * 100);
}

function buildFavoriteSearchUrl(detail: FavoriteSearchDetail): string {
	const params = new URLSearchParams();
	const query = detail.filters
		? `${detail.query}, ${detail.filters}`
		: detail.query;
	params.append("query", query);
	params.append("strategy", detail.strategy);
	if ($model.doc) {
		params.append("doc", $model.doc);
	}
	params.append("peso_fts", detail.peso_fts.toString());
	params.append("peso_semantic", detail.peso_semantic.toString());
	params.append("neighbors", detail.neighbors.toString());
	return `/?${params.toString()}`;
}

let expandedIds = $state<number[]>([]);
let nameFilter = $state("");
let searchesFilter = $state("");
let dateFilter = $state("");

const hasActiveFilters = $derived(
	Boolean(nameFilter.trim() || searchesFilter.trim() || dateFilter.trim()),
);

const filteredItems = $derived(
	filterFavoriteItems(
		$model.items,
		{
			name: nameFilter,
			searches: searchesFilter,
			date: dateFilter,
		},
		strategyLabels,
	),
);

function clearFilters() {
	nameFilter = "";
	searchesFilter = "";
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
</script>

<main class="favorites-route">
	{#if $model.error}
		<div class="route-error-banner" role="alert">{$model.error}</div>
	{/if}
	{#if $model.isLoading && $model.items.length === 0}
		<div class="favorites-workspace" aria-busy="true"></div>
	{:else if $model.items.length > 0}
		<div class="favorites-workspace">
			<header class="favorites-header-bar">
				<div class="header-left">
					<h1 class="favorites-heading">Favoritos</h1>
					<span class="count-pill">
						{$model.items.length}
						{$model.items.length === 1 ? "favorito" : "favoritos"}
					</span>
					<div class="inline-legend" aria-label="Referencia de estrategias">
						<span class="legend-chip">
							<span class="legend-dot fts"></span>
							<span>FTS</span>
						</span>
						<span class="legend-chip">
							<span class="legend-dot reciprocal-rank-fusion"></span>
							<span>Reciprocal Rank Fusion</span>
						</span>
					</div>
				</div>
			</header>

			<div class="favorites-table-viewport">
				<table class="favorites-table">
					<thead>
						<tr class="header-row">
							<th scope="col" class="expand-col" aria-label="Expandir"></th>
							<th scope="col">Nombre</th>
							<th scope="col">Búsquedas</th>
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
										placeholder="Filtrar nombre..."
										aria-label="Filtrar por nombre"
										bind:value={nameFilter}
									/>
								</div>
							</th>
							<th>
								<input
									type="text"
									class="col-filter-input"
									placeholder="Filtrar búsquedas..."
									aria-label="Filtrar por búsquedas"
									bind:value={searchesFilter}
								/>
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
									<span>No hay favoritos que coincidan con los filtros.</span>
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
						{#each filteredItems as fav (fav.id)}
							{@const expanded = isExpanded(fav.id)}
							<tr
								id="card-{fav.nombre}"
								class="summary-row"
								class:expanded
								onclick={(e) => handleRowClick(e, fav.id)}
							>
								<td class="expand-cell">
									<button
										type="button"
										class="expand-btn"
										aria-expanded={expanded}
										aria-label={expanded
											? `Ocultar detalles de ${fav.nombre}`
											: `Ver detalles de ${fav.nombre}`}
										onclick={() => toggleExpand(fav.id)}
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
								<td class="name-cell">
									<span class="name-primary">{fav.nombre}</span>
								</td>
								<td class="tags-cell">
									<div class="tag-list">
										{#each fav.busquedas as busqueda, idx (idx)}
											<span
												class="tag {getBgColor(busqueda[1])}"
												data-tooltip={`La búsqueda fue con: ${busqueda[1]}`}
											>
												#{busqueda[0]}
											</span>
										{/each}
									</div>
								</td>
								<td class="date-cell">{fav.fecha}</td>
								<td class="actions-cell">
									<button
										type="button"
										class="btn search-button btn-xs"
										aria-label="Descargar"
										title="Descargar CSV"
										onclick={() =>
											dispatch({
												type: "DOWNLOAD_CSV_REQUESTED",
												data: fav.data,
												nombre: fav.nombre,
											})}
									>
										Descargar
									</button>
									<button
										type="button"
										class="btn delete-button btn-xs"
										aria-label="Borrar de favoritos"
										title="Borrar de favoritos"
										onclick={() =>
											dispatch({
												type: "DELETE_REQUESTED",
												nombre: fav.nombre,
											})}
									>
										Borrar
									</button>
								</td>
							</tr>

							{#if expanded}
								{@const itemCount = savedCount(fav.data)}
								{@const details = favoriteDetails(fav)}
								<tr class="detail-row">
									<td colspan="5" class="detail-cell">
										<div class="detail-meta-strip">
											<span>
												<strong>Dataset:</strong> {$model.doc ?? "—"}
											</span>
											<span class="sep">&middot;</span>
											<span class="tabular-val">
												<strong>Elementos guardados:</strong>
												{itemCount}
												{itemCount === 1 ? "registro" : "registros"}
											</span>
										</div>

										<div class="detail-searches">
											{#each details as detail, idx (idx)}
												<div class="detail-search-card">
													<dl class="detail-grid">
														<div class="detail-entry">
															<dt>Consulta completa</dt>
															<dd class="mono-val">{detail.query}</dd>
														</div>
														<div class="detail-entry">
															<dt>Filtros</dt>
															<dd>
																{#if detail.filters}
																	<code class="filter-code">{detail.filters}</code>
																{:else}
																	<span class="muted-val">Ninguno</span>
																{/if}
															</dd>
														</div>
														<div class="detail-entry">
															<dt>Estrategia</dt>
															<dd>
																<span class="strategy-tag {getBgColor(detail.strategy)}">
																	{strategyLabels[detail.strategy] ?? detail.strategy}
																</span>
															</dd>
														</div>
														<div class="detail-entry">
															<dt>Nº Vecinos</dt>
															<dd class="tabular-val">{detail.neighbors}</dd>
														</div>
														<div class="detail-entry">
															<dt>Pesos de búsqueda</dt>
															<dd class="weights-inline tabular-val">
																{#if detail.peso_fts + detail.peso_semantic > 0}
																	<span>FTS: {ftsPercent(detail)}%</span>
																	<span class="sep">&middot;</span>
																	<span>Semántica: {semanticPercent(detail)}%</span>
																{:else}
																	<span>FTS: 100%</span>
																{/if}
															</dd>
														</div>
													</dl>
													<div class="detail-search-action">
														<a
															href={buildFavoriteSearchUrl(detail)}
															class="btn search-button btn-xs"
														>
															Buscar
														</a>
													</div>
												</div>
											{/each}
										</div>
									</td>
								</tr>
							{/if}
						{/each}
					</tbody>
				</table>
			</div>

			<footer class="favorites-footer">
				<span>
					{#if hasActiveFilters}
						Mostrando {filteredItems.length} de {$model.items.length}
						{$model.items.length === 1 ? "favorito" : "favoritos"}
					{:else}
						Total: {$model.items.length}
						{$model.items.length === 1 ? "favorito" : "favoritos"}
					{/if}
				</span>
				<span class="footer-hint">Hacé clic en una fila para ver los detalles</span>
			</footer>
		</div>
	{:else}
		<Empty
			titulo="No tienes ningún favorito"
			motivo="Parece que aún no has agregado ningún favorito. Guarda tus búsquedas más importantes para acceder a ellas fácilmente en el futuro."
			solucion="Empieza explorando y haz clic en el botón 'Guardar como favorito' para añadir uno."
		/>
	{/if}
</main>

<style>
.favorites-route {
	flex: 1;
	min-height: 0;
	display: flex;
	flex-direction: column;
	overflow: hidden;
	background: var(--surface-canvas);
}

.route-error-banner {
	margin: 0.75rem 1rem 0;
	padding: 0.65rem 0.9rem;
	border-radius: 8px;
	background: #fef2f2;
	border: 1px solid #fecaca;
	color: #991b1b;
	font-size: 0.9rem;
	flex-shrink: 0;
}

.favorites-workspace {
	display: flex;
	flex-direction: column;
	flex: 1;
	min-height: 0;
	height: 100%;
	background: var(--surface-canvas);
	overflow: hidden;
}

.favorites-header-bar {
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
	gap: 0.65rem;
	flex-wrap: wrap;
}

.favorites-heading {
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

.inline-legend {
	display: inline-flex;
	align-items: center;
	gap: 0.65rem;
	margin-left: 0.35rem;
	font-size: 0.82rem;
	color: var(--text-muted);
}

.legend-chip {
	display: inline-flex;
	align-items: center;
	gap: 0.35rem;
}

.legend-dot {
	width: 9px;
	height: 9px;
	border-radius: 999px;
	display: inline-block;
}

.favorites-table-viewport {
	flex: 1;
	min-height: 0;
	width: 100%;
	overflow: auto;
}

.favorites-table {
	width: 100%;
	border-collapse: separate;
	border-spacing: 0;
	font-size: 0.94rem;
	font-variant-numeric: tabular-nums;
}

.favorites-table thead {
	position: sticky;
	top: 0;
	z-index: 4;
}

.favorites-table thead .header-row th {
	text-align: left;
	padding: 0.65rem 0.9rem 0.45rem;
	font-size: 0.86rem;
	font-weight: 600;
	color: var(--text-secondary);
	background: var(--surface-subtle);
	border-bottom: 1px solid var(--border-hairline);
	white-space: nowrap;
}

.favorites-table thead .filter-row th {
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

.col-filter-input {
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

.date-col {
	width: 12rem;
}

.actions-col {
	width: 12rem;
	text-align: right !important;
}

.summary-row {
	cursor: pointer;
	transition: background-color 80ms ease;
}

.summary-row:hover,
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

.name-primary {
	font-weight: 600;
	color: var(--text-primary);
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

/* Expanded detail row */
.detail-row .detail-cell {
	padding: 0.9rem 1.15rem 1rem 3.5rem;
	background: #fafbfc;
	border-bottom: 1px solid var(--border-subtle);
}

.detail-meta-strip {
	display: flex;
	align-items: center;
	gap: 0.5rem;
	margin-bottom: 0.7rem;
	font-size: 0.86rem;
	color: var(--text-secondary);
	flex-wrap: wrap;
}

.detail-searches {
	display: flex;
	flex-direction: column;
	gap: 0.65rem;
}

.detail-search-card {
	display: flex;
	align-items: center;
	justify-content: space-between;
	gap: 1rem;
	padding: 0.7rem 0.9rem;
	background: var(--surface-canvas);
	border: 1px solid var(--border-subtle);
	border-radius: 7px;
	flex-wrap: wrap;
}

.detail-grid {
	flex: 1;
	display: grid;
	grid-template-columns: repeat(auto-fit, minmax(10.5rem, 1fr));
	gap: 0.75rem 1.25rem;
	margin: 0;
}

.detail-entry {
	display: flex;
	flex-direction: column;
	gap: 0.25rem;
}

.detail-entry dt {
	font-size: 0.76rem;
	font-weight: 600;
	text-transform: uppercase;
	letter-spacing: 0.03em;
	color: var(--text-muted);
}

.detail-entry dd {
	font-size: 0.9rem;
	font-weight: 500;
	color: var(--text-primary);
	margin: 0;
	word-break: break-word;
}

.detail-search-action {
	flex-shrink: 0;
}

.mono-val,
.filter-code {
	font-family: var(--font-mono);
	font-size: 0.86rem;
}

.filter-code {
	background: var(--surface-subtle);
	border: 1px solid var(--border-subtle);
	border-radius: 4px;
	padding: 0.1rem 0.4rem;
}

.muted-val {
	color: var(--text-muted);
	font-weight: 400;
}

.weights-inline {
	display: inline-flex;
	align-items: center;
	gap: 0.35rem;
}

.sep {
	color: var(--border-strong);
}

.tabular-val {
	font-variant-numeric: tabular-nums;
}

.favorites-footer {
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
