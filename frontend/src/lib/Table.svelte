<script lang="ts">
import { cellKey, cellPreviewText, isCellLong } from "./search/state";

let {
	columns,
	columnOrder,
	rows,
	statusMessage,
	isLoading,
	page,
	totalPages,
	rowOffset,
	expandedCells,
	hiddenColumnIndices,
	selectedColumns,
	selectedRows,
	onPageChange,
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
	statusMessage: string;
	isLoading: boolean;
	page: number;
	totalPages: number;
	rowOffset: number;
	expandedCells: string[];
	hiddenColumnIndices: number[];
	selectedColumns: number[];
	selectedRows: number[];
	onPageChange: (page: number) => void;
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
        {#each [0, 1, 2, 3, 4] as idx (idx)}
            <div class="skeleton-row">
                <div class="skeleton-bar short"></div>
                <div class="skeleton-bar medium"></div>
                <div class="skeleton-bar long"></div>
            </div>
        {/each}
    </div>
{/if}

{#if columns.length > 0}
    <div class="tooltip">
        Hacé clic en los encabezados para elegir columnas, arrastralos para reordenarlos, usá <strong>×</strong> para ocultarlas, o hacé clic en una fila (o <strong>Shift+clic</strong> / <strong>↑ ↓</strong> y <strong>Espacio</strong>) para seleccionar filas.
    </div>

    <div class="table-header">
        <div class="table-header-left">
            <div class="result-count">{statusMessage}</div>
            {#if hiddenCols.length > 0 || isCustomOrder}
                <div class="hidden-cols-inline" aria-label="Columnas ocultas">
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
        </div>
        <div class="pagination">
            <button
                type="button"
                disabled={page <= 0}
                onclick={() => onPageChange(0)}
            >
                &laquo;
            </button>
            <button
                type="button"
                disabled={page <= 0}
                onclick={() => onPageChange(page - 1)}
            >
                &lsaquo;
            </button>
            <span class="page-info">Página {page + 1} de {totalPages}</span>
            <button
                type="button"
                disabled={page >= totalPages - 1}
                onclick={() => onPageChange(page + 1)}
            >
                &rsaquo;
            </button>
            <button
                type="button"
                disabled={page >= totalPages - 1}
                onclick={() => onPageChange(totalPages - 1)}
            >
                &raquo;
            </button>
        </div>
    </div>
    <div class="table-scroll">
        <table class="modern-table" id="table-content">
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
                    <th scope="col" class="inspect-col">Detalle</th>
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
                        <td class="inspect-cell">
                            <button
                                type="button"
                                class="inspect-btn"
                                title="Ver fila completa"
                                onclick={() => onInspectRow(absRowIdx)}
                            >
                                Ver
                            </button>
                        </td>
                        {#each visibleCols as col (col.index)}
                            {@const cell = row[col.index] ?? ""}
                            {@const key = cellKey(absRowIdx, col.index)}
                            {@const longCell = Boolean(cell) && isCellLong(cell)}
                            {@const expanded = expandedCells.includes(key)}
                            <td>
                                {#if !cell}
                                    &nbsp;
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
{/if}

<style>
    .table-scroll {
        margin: 1rem 2rem 2rem;
        max-width: calc(100% - 4rem);
        overflow-x: auto;
        background: white;
        border-radius: var(--my-border-radius);
        border: 1px solid #e2e6eb;
        box-shadow: var(--my-popup-shadow);
    }

    .modern-table {
        width: 100%;
        margin: 0;
        background-color: white;
        border-collapse: collapse;
        font-size: 0.95rem;
    }

    .modern-table thead {
        background-color: rgba(0, 0, 0, 0.05);
    }

    .modern-table th {
        text-align: left;
        padding: 12px;
        font-size: 16px;
        background: var(--my-light-gray);
        font-weight: 600;
        text-transform: uppercase;
        letter-spacing: 0.5px;
        cursor: pointer;
    }

    .modern-table th:hover {
        background-color: #f9fafb;
        color: var(--my-green);
    }

    .modern-table th.selected-col {
        color: var(--my-dark-green);
        background-color: #e2efe7;
    }

    .modern-table th:active {
        background-color: #93c5fd;
    }

    .modern-table td {
        padding: 12px;
        border-top: 1px solid rgba(0, 0, 0, 0.05);
        vertical-align: top;
        max-width: 24rem;
        overflow-wrap: anywhere;
        font-family: var(--font-mono);
    }

    .cell-collapsed,
    .cell-expanded {
        word-break: break-word;
    }

    .cell-toggle {
        display: inline-block;
        margin-left: 0.4rem;
        margin-top: 0.2rem;
        padding: 0.1rem 0.45rem;
        font-size: 0.78rem;
        font-weight: 600;
        color: var(--my-dark-green);
        background: #e2efe7;
        border: 1px solid var(--my-green);
        border-radius: 4px;
        cursor: pointer;
    }

    .cell-toggle:hover {
        background: var(--my-green);
        color: white;
    }

    .inspect-col {
        width: 4.5rem;
        cursor: default;
    }

    .select-col,
    .select-cell {
        width: 2.75rem;
        text-align: center;
        cursor: default;
    }

    .select-col input,
    .select-cell input {
        display: inline-block;
        width: 1rem;
        height: 1rem;
        cursor: pointer;
    }

    .modern-table tbody tr {
        cursor: pointer;
    }

    .modern-table tbody tr:focus {
        outline: 2px solid var(--my-green);
        outline-offset: -2px;
    }

    .modern-table tbody tr.row-selected {
        background-color: #eef8f2;
    }

    .table-header-left {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 0.5rem 0.75rem;
    }

    .hidden-cols-inline {
        display: inline-flex;
        align-items: center;
        gap: 0.3rem;
        flex-wrap: wrap;
    }

    .col-vis-chip {
        font-family: var(--font-mono);
        font-size: 0.74rem;
        padding: 0.14rem 0.5rem;
        border-radius: 999px;
        border: 1px dashed #c4ccd4;
        background: white;
        color: var(--my-mid-gray);
        cursor: pointer;
        transition: background-color 140ms ease, border-color 140ms ease, color 140ms ease;
    }

    .col-vis-chip:hover {
        background: #e2efe7;
        border-color: var(--my-green);
        color: var(--my-dark-green);
    }

    .col-vis-reset {
        font-size: 0.74rem;
        padding: 0.14rem 0.5rem;
        border-radius: 999px;
        border: 1px dashed #b8c2cc;
        background: transparent;
        color: var(--my-dark-gray);
        cursor: pointer;
    }

    .col-vis-reset:hover {
        border-color: var(--my-dark-green);
        color: var(--my-dark-green);
    }

    .th-inner {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 0.4rem;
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
        width: 1.15rem;
        height: 1.15rem;
        padding: 0;
        border: none;
        border-radius: 4px;
        background: transparent;
        color: inherit;
        font-size: 0.95rem;
        line-height: 1;
        opacity: 0.35;
        cursor: pointer;
        transition: opacity 120ms ease, background-color 120ms ease;
    }

    .modern-table th:hover .th-hide-btn,
    .th-hide-btn:focus-visible {
        opacity: 0.85;
    }

    .th-hide-btn:hover {
        opacity: 1;
        background: rgba(0, 0, 0, 0.08);
    }

    .modern-table th.draggable-col {
        cursor: grab;
    }

    .modern-table th.dragging-col {
        opacity: 0.45;
        cursor: grabbing;
    }

    .modern-table th.drag-over-col {
        box-shadow: inset 3px 0 0 var(--my-dark-green);
        background-color: #dcebe2;
    }

    .inspect-cell {
        white-space: nowrap;
    }

    .inspect-btn {
        padding: 0.2rem 0.5rem;
        font-size: 0.78rem;
        font-weight: 600;
        color: var(--my-dark-gray);
        background: var(--my-light-gray);
        border: 1px solid #d5d9df;
        border-radius: 4px;
        cursor: pointer;
    }

    .inspect-btn:hover {
        border-color: var(--my-dark-green);
        color: var(--my-dark-green);
    }

    .modern-table tr:hover {
        background-color: rgba(0, 0, 0, 0.02);
    }

    .skeleton-table {
        margin: 1.5rem 2rem;
        background: white;
        border: 1px solid #e2e6eb;
        border-radius: var(--my-border-radius);
        padding: 1rem 1.25rem;
        box-shadow: var(--my-shadow);
    }

    .skeleton-header {
        font-size: 0.88rem;
        font-weight: 600;
        color: var(--my-mid-gray);
        margin-bottom: 0.9rem;
    }

    .skeleton-row {
        display: grid;
        grid-template-columns: 1fr 2fr 3fr;
        gap: 1rem;
        padding: 0.7rem 0;
        border-top: 1px solid #eef0f3;
    }

    .skeleton-bar {
        height: 12px;
        border-radius: 6px;
        background: linear-gradient(90deg, #eceff3 25%, #f6f8fa 50%, #eceff3 75%);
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
