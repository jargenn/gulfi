<script lang="ts">
import { cellKey, cellPreviewText, isCellLong } from "./search/state";

let {
	columns,
	columnOrder,
	rows,
	totalRows,
	statusMessage,
	isLoading,
	page,
	pageSize,
	pageSizeOptions,
	totalPages,
	rowOffset,
	expandedCells,
	hiddenColumnIndices,
	selectedColumns,
	selectedRows,
	onPageChange,
	onPageSizeChange,
	onToggleColumn,
	onToggleColumnVisibility,
	onReorderColumn,
	onResetColumnOrder,
	onToggleRow,
	onTogglePageRows,
	onToggleCell,
	onInspectRow,
}: {
	columns: string[];
	columnOrder: number[];
	rows: string[][];
	totalRows: number;
	statusMessage: string;
	isLoading: boolean;
	page: number;
	pageSize: number;
	pageSizeOptions: readonly number[];
	totalPages: number;
	rowOffset: number;
	expandedCells: string[];
	hiddenColumnIndices: number[];
	selectedColumns: number[];
	selectedRows: number[];
	onPageChange: (page: number) => void;
	onPageSizeChange: (pageSize: number) => void;
	onToggleColumn: (columnIndex: number) => void;
	onToggleColumnVisibility: (columnIndex: number) => void;
	onReorderColumn: (fromColIndex: number, toColIndex: number) => void;
	onResetColumnOrder: () => void;
	onToggleRow: (rowIndex: number, shiftKey: boolean) => void;
	onTogglePageRows: () => void;
	onToggleCell: (key: string) => void;
	onInspectRow: (rowIndex: number) => void;
} = $props();

const orderedCols = $derived.by(() => {
	const order =
		columnOrder.length === columns.length
			? columnOrder
			: columns.map((_, idx) => idx);
	return order.map((index) => ({ name: columns[index] ?? "", index }));
});

const visibleCols = $derived(
	orderedCols.filter(({ index }) => !hiddenColumnIndices.includes(index)),
);

const hiddenCols = $derived(
	orderedCols.filter(({ index }) => hiddenColumnIndices.includes(index)),
);

const isCustomOrder = $derived(
	columnOrder.length === columns.length &&
		columnOrder.some((colIdx, pos) => colIdx !== pos),
);

const visiblePages = $derived.by(() => {
	const pages: (number | "ellipsis")[] = [];
	if (totalPages <= 7) {
		for (let i = 0; i < totalPages; i++) pages.push(i);
		return pages;
	}
	pages.push(0);
	const start = Math.max(1, page - 1);
	const end = Math.min(totalPages - 2, page + 1);
	if (start > 1) pages.push("ellipsis");
	for (let i = start; i <= end; i++) pages.push(i);
	if (end < totalPages - 2) pages.push("ellipsis");
	pages.push(totalPages - 1);
	return pages;
});

const rangeLabel = $derived.by(() => {
	if (totalRows === 0) return statusMessage;
	const from = rowOffset + 1;
	const to = Math.min(totalRows, rowOffset + rows.length);
	return `Mostrando ${from}–${to} de ${totalRows.toLocaleString("es-AR")}`;
});

let draggingCol = $state<number | null>(null);
let dragOverCol = $state<number | null>(null);

function handleDragStart(event: DragEvent, colIndex: number) {
	draggingCol = colIndex;
	if (event.dataTransfer) {
		event.dataTransfer.effectAllowed = "move";
		event.dataTransfer.setData("text/plain", String(colIndex));
	}
}

function handleDragOver(event: DragEvent, colIndex: number) {
	if (draggingCol === null || draggingCol === colIndex) return;
	event.preventDefault();
	if (event.dataTransfer) {
		event.dataTransfer.dropEffect = "move";
	}
	dragOverCol = colIndex;
}

function handleDragLeave(colIndex: number) {
	if (dragOverCol === colIndex) {
		dragOverCol = null;
	}
}

function handleDrop(event: DragEvent, colIndex: number) {
	event.preventDefault();
	const from = draggingCol;
	draggingCol = null;
	dragOverCol = null;
	if (from !== null && from !== colIndex) {
		onReorderColumn(from, colIndex);
	}
}

function handleDragEnd() {
	draggingCol = null;
	dragOverCol = null;
}

const allPageRowsSelected = $derived(
	rows.length > 0 &&
		rows.every((_, idx) => selectedRows.includes(rowOffset + idx)),
);

function handleRowClick(event: MouseEvent, absIdx: number) {
	const target = event.target as HTMLElement | null;
	if (target?.closest("button, a, input")) return;
	if (window.getSelection()?.toString()) return;
	onToggleRow(absIdx, event.shiftKey);
}

function handleRowKeydown(event: KeyboardEvent, localIdx: number) {
	const absIdx = rowOffset + localIdx;
	if (event.key === " " || event.key === "Enter") {
		if ((event.target as HTMLElement)?.tagName === "BUTTON") return;
		event.preventDefault();
		onToggleRow(absIdx, event.shiftKey);
		return;
	}

	if (event.key === "ArrowDown" || event.key === "ArrowUp") {
		const nextLocal =
			event.key === "ArrowDown" ? localIdx + 1 : localIdx - 1;
		if (nextLocal < 0 || nextLocal >= rows.length) return;
		event.preventDefault();
		if (event.shiftKey) {
			onToggleRow(rowOffset + nextLocal, true);
		}
		const tbody = (event.currentTarget as HTMLElement).parentElement;
		const nextRow = tbody?.children[nextLocal] as HTMLElement | undefined;
		nextRow?.focus();
	}
}
</script>

{#if isLoading}
	<div class="skeleton-table" aria-busy="true" aria-label="Cargando resultados">
		<div class="skeleton-header">Buscando resultados...</div>
		{#each [0, 1, 2, 3, 4, 5, 6, 7] as idx (idx)}
			<div class="skeleton-row">
				<div class="skeleton-bar short"></div>
				<div class="skeleton-bar medium"></div>
				<div class="skeleton-bar long"></div>
				<div class="skeleton-bar medium"></div>
			</div>
		{/each}
	</div>
{:else if columns.length > 0}
	{#if hiddenCols.length > 0 || isCustomOrder}
		<div class="table-subbar" aria-label="Columnas ocultas y orden">
			{#if hiddenCols.length > 0}
				<span class="subbar-label">Ocultas:</span>
				{#each hiddenCols as col (col.index)}
					<button
						type="button"
						class="col-vis-chip"
						title={`Mostrar columna ${col.name}`}
						onclick={() => onToggleColumnVisibility(col.index)}
					>
						+ {col.name}
					</button>
				{/each}
			{/if}
			{#if isCustomOrder}
				<button
					type="button"
					class="col-vis-reset"
					onclick={onResetColumnOrder}
				>
					Restablecer orden
				</button>
			{/if}
		</div>
	{/if}

	<div class="table-viewport">
		<table class="data-grid" id="table-content">
			<thead>
				<tr>
					<th scope="col" class="select-col">
						<input
							type="checkbox"
							aria-label="Seleccionar filas de esta página"
							checked={allPageRowsSelected}
							onchange={onTogglePageRows}
						/>
					</th>
					<th scope="col" class="index-col">#</th>
					<th scope="col" class="inspect-col" aria-label="Detalle"></th>
					{#each visibleCols as col (col.index)}
						<th
							scope="col"
							class="draggable-col"
							class:selected-col={selectedColumns.includes(col.index)}
							class:dragging-col={draggingCol === col.index}
							class:drag-over-col={dragOverCol === col.index}
							draggable={true}
							ondragstart={(e) => handleDragStart(e, col.index)}
							ondragover={(e) => handleDragOver(e, col.index)}
							ondragleave={() => handleDragLeave(col.index)}
							ondrop={(e) => handleDrop(e, col.index)}
							ondragend={handleDragEnd}
							onclick={() => onToggleColumn(col.index)}
						>
							<div class="th-inner">
								<span class="th-label">{col.name}</span>
								<button
									type="button"
									class="th-hide-btn"
									title={`Ocultar columna ${col.name}`}
									aria-label={`Ocultar columna ${col.name}`}
									draggable={false}
									onclick={(e) => {
										e.stopPropagation();
										onToggleColumnVisibility(col.index);
									}}
								>
									&times;
								</button>
							</div>
						</th>
					{/each}
				</tr>
			</thead>
			<tbody>
				{#each rows as row, rowIdx (rowOffset + rowIdx)}
					{@const absRowIdx = rowOffset + rowIdx}
					{@const rowSelected = selectedRows.includes(absRowIdx)}
					<tr
						tabindex="0"
						class:row-selected={rowSelected}
						onclick={(e) => handleRowClick(e, absRowIdx)}
						onkeydown={(e) => handleRowKeydown(e, rowIdx)}
					>
						<td class="select-cell">
							<input
								type="checkbox"
								aria-label={`Seleccionar fila ${absRowIdx + 1}`}
								checked={rowSelected}
								onclick={(e) => {
									e.stopPropagation();
									onToggleRow(absRowIdx, e.shiftKey);
								}}
							/>
						</td>
						<td class="index-cell">{absRowIdx + 1}</td>
						<td class="inspect-cell">
							<button
								type="button"
								class="inspect-btn"
								title="Ver fila completa"
								aria-label={`Ver fila ${absRowIdx + 1}`}
								onclick={() => onInspectRow(absRowIdx)}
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
									<path d="M15 3h6v6" />
									<path d="M9 21H3v-6" />
									<path d="m21 3-7 7" />
									<path d="m3 21 7-7" />
								</svg>
							</button>
						</td>
						{#each visibleCols as col (col.index)}
							{@const cell = row[col.index] ?? ""}
							{@const key = cellKey(absRowIdx, col.index)}
							{@const longCell = Boolean(cell) && isCellLong(cell)}
							{@const expanded = expandedCells.includes(key)}
							<td class:selected-col-cell={selectedColumns.includes(col.index)}>
								{#if !cell}
									<span class="empty-cell">—</span>
								{:else if longCell && !expanded}
									<span class="cell-collapsed">{cellPreviewText(cell)}</span>
									<button
										type="button"
										class="cell-toggle"
										onclick={() => onToggleCell(key)}
									>
										Ver más
									</button>
								{:else if longCell}
									<div class="cell-expanded">{@html cell}</div>
									<button
										type="button"
										class="cell-toggle"
										onclick={() => onToggleCell(key)}
									>
										Ver menos
									</button>
								{:else}
									{@html cell}
								{/if}
							</td>
						{/each}
					</tr>
				{/each}
			</tbody>
		</table>
	</div>

	<footer class="table-footer">
		<div class="footer-left">
			<span class="footer-status">{rangeLabel}</span>
			{#if statusMessage}
				<span class="footer-sep" aria-hidden="true">&middot;</span>
				<span class="footer-timing">{statusMessage}</span>
			{/if}
			<span
				class="footer-help"
				title="Clic en encabezado: seleccionar columna · Arrastrar: reordenar · ×: ocultar · Shift+clic o ↑↓+Espacio: seleccionar filas"
			>
				?
			</span>
		</div>

		<div class="footer-right">
			<nav class="pager" aria-label="Paginación">
				<button
					type="button"
					class="pager-btn"
					aria-label="Página anterior"
					disabled={page <= 0}
					onclick={() => onPageChange(page - 1)}
				>
					&lsaquo;
				</button>

				{#each visiblePages as item, idx (idx)}
					{#if item === "ellipsis"}
						<span class="pager-ellipsis">&hellip;</span>
					{:else}
						<button
							type="button"
							class="pager-btn"
							class:active={item === page}
							aria-current={item === page ? "page" : undefined}
							onclick={() => onPageChange(item)}
						>
							{item + 1}
						</button>
					{/if}
				{/each}

				<button
					type="button"
					class="pager-btn"
					aria-label="Página siguiente"
					disabled={page >= totalPages - 1}
					onclick={() => onPageChange(page + 1)}
				>
					&rsaquo;
				</button>
			</nav>

			<label class="page-size-picker">
				<span>Filas</span>
				<select
					aria-label="Filas por página"
					value={pageSize}
					onchange={(e) =>
						onPageSizeChange(Number((e.currentTarget as HTMLSelectElement).value))}
				>
					{#each pageSizeOptions as size (size)}
						<option value={size}>{size}</option>
					{/each}
				</select>
			</label>
		</div>
	</footer>
{/if}

<style>
.table-subbar {
	display: flex;
	align-items: center;
	gap: 0.35rem;
	flex-wrap: wrap;
	padding: 0.35rem 1rem;
	background: var(--surface-subtle);
	border-bottom: 1px solid var(--border-hairline);
	flex-shrink: 0;
}

.subbar-label {
	font-size: 0.84rem;
	color: var(--text-muted);
}

.col-vis-chip {
	font-family: var(--font-mono);
	font-size: 0.82rem;
	padding: 0.16rem 0.55rem;
	border-radius: 999px;
	border: 1px dashed var(--border-strong);
	background: var(--surface-canvas);
	color: var(--text-muted);
	cursor: pointer;
	transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
}

.col-vis-chip:hover {
	background: var(--accent-tint);
	border-color: var(--my-green);
	color: var(--my-dark-green);
}

.col-vis-reset {
	font-size: 0.82rem;
	padding: 0.16rem 0.55rem;
	border-radius: 999px;
	border: 1px solid var(--border-subtle);
	background: var(--surface-canvas);
	color: var(--text-secondary);
	cursor: pointer;
}

.col-vis-reset:hover {
	border-color: var(--my-green);
	color: var(--my-dark-green);
}

.table-viewport {
	flex: 1;
	min-height: 0;
	width: 100%;
	overflow: auto;
	background: var(--surface-canvas);
}

.data-grid {
	width: 100%;
	border-collapse: separate;
	border-spacing: 0;
	font-size: 0.94rem;
	line-height: 1.45;
	font-variant-numeric: tabular-nums;
}

.data-grid thead th {
	position: sticky;
	top: 0;
	z-index: 5;
	text-align: left;
	padding: 0.65rem 0.9rem;
	font-size: 0.86rem;
	font-weight: 600;
	color: var(--text-secondary);
	background: var(--surface-subtle);
	border-bottom: 1px solid var(--border-subtle);
	white-space: nowrap;
	user-select: none;
	transition: background-color 120ms ease, color 120ms ease;
}

.data-grid thead th.draggable-col {
	cursor: grab;
}

.data-grid thead th.draggable-col:hover {
	background: var(--surface-hover);
	color: var(--text-primary);
}

.data-grid thead th.selected-col {
	background: var(--my-green);
	color: #ffffff;
	border-bottom-color: var(--my-dark-green);
}

.data-grid thead th.selected-col:hover {
	background: var(--my-dark-green);
	color: #ffffff;
}

.data-grid thead th.selected-col .th-hide-btn:hover {
	background: rgba(255, 255, 255, 0.2);
}

.data-grid thead th.dragging-col {
	opacity: 0.45;
	cursor: grabbing;
}

.data-grid thead th.drag-over-col {
	box-shadow: inset 3px 0 0 var(--my-dark-green);
	background: var(--accent-tint);
	color: var(--my-dark-green);
}

.data-grid tbody td {
	padding: 0.62rem 0.9rem;
	border-bottom: 1px solid var(--border-hairline);
	vertical-align: top;
	max-width: 28rem;
	overflow-wrap: anywhere;
	color: var(--text-primary);
}

.data-grid tbody td.selected-col-cell {
	background: rgba(46, 125, 82, 0.065);
}

.data-grid tbody tr {
	cursor: pointer;
	transition: background-color 80ms ease;
}

.data-grid tbody tr:hover {
	background: var(--surface-subtle);
}

.data-grid tbody tr:focus {
	outline: 2px solid var(--my-green);
	outline-offset: -2px;
}

.data-grid tbody tr.row-selected {
	background: var(--accent-tint);
}

.select-col,
.select-cell {
	width: 2.6rem;
	padding-left: 0.85rem !important;
	padding-right: 0.3rem !important;
	text-align: center;
	cursor: default;
}

.select-col input,
.select-cell input {
	display: inline-block;
	width: 1rem;
	height: 1rem;
	accent-color: var(--my-green);
	cursor: pointer;
	vertical-align: middle;
}

.index-col,
.index-cell {
	width: 3rem;
	text-align: right;
	color: var(--text-muted) !important;
	font-size: 0.86rem;
	padding-left: 0.4rem !important;
	padding-right: 0.55rem !important;
	user-select: none;
}

.inspect-col,
.inspect-cell {
	width: 2.3rem;
	padding-left: 0.25rem !important;
	padding-right: 0.4rem !important;
	text-align: center;
}

.inspect-btn {
	display: inline-flex;
	align-items: center;
	justify-content: center;
	width: 28px;
	height: 28px;
	padding: 0;
	border: 1px solid transparent;
	border-radius: 6px;
	background: transparent;
	color: var(--text-muted);
	cursor: pointer;
	opacity: 0.6;
	transition: opacity 120ms ease, background-color 120ms ease, color 120ms ease;
}

.data-grid tbody tr:hover .inspect-btn,
.inspect-btn:focus-visible {
	opacity: 1;
}

.inspect-btn:hover {
	background: var(--surface-hover);
	border-color: var(--border-subtle);
	color: var(--my-dark-green);
}

.th-inner {
	display: flex;
	align-items: center;
	justify-content: space-between;
	gap: 0.35rem;
}

.th-label {
	overflow: hidden;
	text-overflow: ellipsis;
}

.th-hide-btn {
	flex-shrink: 0;
	display: inline-flex;
	align-items: center;
	justify-content: center;
	width: 1.1rem;
	height: 1.1rem;
	padding: 0;
	border: none;
	border-radius: 4px;
	background: transparent;
	color: inherit;
	font-size: 0.9rem;
	line-height: 1;
	opacity: 0;
	cursor: pointer;
	transition: opacity 120ms ease, background-color 120ms ease;
}

.data-grid thead th:hover .th-hide-btn,
.th-hide-btn:focus-visible {
	opacity: 0.75;
}

.th-hide-btn:hover {
	opacity: 1;
	background: rgba(17, 24, 39, 0.08);
}

.empty-cell {
	color: var(--border-strong);
}

.cell-collapsed,
.cell-expanded {
	word-break: break-word;
}

.cell-toggle {
	display: inline-block;
	margin-left: 0.4rem;
	padding: 0.1rem 0.5rem;
	font-size: 0.82rem;
	font-weight: 600;
	color: var(--my-dark-green);
	background: var(--accent-tint);
	border: 1px solid var(--accent-border);
	border-radius: 4px;
	cursor: pointer;
}

.cell-toggle:hover {
	background: var(--my-green);
	border-color: var(--my-green);
	color: white;
}

/* Sticky bottom footer bar */
.table-footer {
	display: flex;
	align-items: center;
	justify-content: space-between;
	gap: 0.85rem;
	padding: 0.55rem 1rem;
	border-top: 1px solid var(--border-subtle);
	background: var(--surface-subtle);
	font-size: 0.88rem;
	color: var(--text-muted);
	flex-shrink: 0;
	flex-wrap: wrap;
}

.footer-left {
	display: flex;
	align-items: center;
	gap: 0.5rem;
	flex-wrap: wrap;
	font-variant-numeric: tabular-nums;
}

.footer-status {
	color: var(--text-secondary);
	font-weight: 500;
}

.footer-sep {
	color: var(--border-strong);
}

.footer-timing {
	color: var(--text-muted);
}

.footer-help {
	display: inline-flex;
	align-items: center;
	justify-content: center;
	width: 20px;
	height: 20px;
	border-radius: 999px;
	border: 1px solid var(--border-strong);
	font-size: 0.78rem;
	font-weight: 600;
	color: var(--text-muted);
	cursor: help;
}

.footer-right {
	display: flex;
	align-items: center;
	gap: 1rem;
}

.pager {
	display: flex;
	align-items: center;
	gap: 0.25rem;
}

.pager-btn {
	min-width: 32px;
	height: 32px;
	padding: 0 0.5rem;
	border: 1px solid transparent;
	border-radius: 6px;
	background: transparent;
	color: var(--text-secondary);
	font-size: 0.88rem;
	font-weight: 500;
	font-variant-numeric: tabular-nums;
	cursor: pointer;
	display: inline-flex;
	align-items: center;
	justify-content: center;
	transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
}

.pager-btn:hover:not(:disabled) {
	background: var(--surface-canvas);
	border-color: var(--border-subtle);
	color: var(--text-primary);
}

.pager-btn.active {
	background: var(--surface-canvas);
	border-color: var(--my-green);
	color: var(--my-dark-green);
	font-weight: 700;
}

.pager-btn:disabled {
	opacity: 0.35;
	cursor: not-allowed;
}

.pager-ellipsis {
	padding: 0 0.25rem;
	color: var(--text-muted);
}

.page-size-picker {
	display: inline-flex;
	align-items: center;
	gap: 0.45rem;
	margin: 0;
	font-size: 0.86rem;
	font-weight: 500;
	color: var(--text-muted);
}

.page-size-picker select {
	width: auto;
	height: 32px;
	padding: 0 0.5rem;
	font-size: 0.86rem;
	font-weight: 600;
	border: 1px solid var(--border-subtle);
	border-radius: 6px;
	background: var(--surface-canvas);
	color: var(--text-primary);
	cursor: pointer;
}

/* Loading skeleton */
.skeleton-table {
	flex: 1;
	padding: 1rem 1.25rem;
	background: var(--surface-canvas);
}

.skeleton-header {
	font-size: 0.82rem;
	font-weight: 600;
	color: var(--text-muted);
	margin-bottom: 0.85rem;
}

.skeleton-row {
	display: grid;
	grid-template-columns: 1fr 2fr 3fr 1.5fr;
	gap: 1rem;
	padding: 0.65rem 0;
	border-top: 1px solid var(--border-hairline);
}

.skeleton-bar {
	height: 11px;
	border-radius: 5px;
	background: linear-gradient(90deg, #eef0f3 25%, #f8f9fb 50%, #eef0f3 75%);
	background-size: 200% 100%;
	animation: shimmer 1.1s linear infinite;
}

.skeleton-bar.short {
	width: 70%;
}

.skeleton-bar.medium {
	width: 85%;
}

.skeleton-bar.long {
	width: 95%;
}

@keyframes shimmer {
	0% {
		background-position: 200% 0;
	}
	100% {
		background-position: -200% 0;
	}
}
</style>
